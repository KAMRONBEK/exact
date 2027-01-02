use crate::{
    census::Census,
    expr::{finite, Scope},
    lowering,
    plan::Plan,
    projection::styles,
    resource::quote,
};
use exact_kernel_style::{StyleId, StyleProps};
use exact_plan::{ArmsId, BindingKind, BindingsRow, Code, NodesId, Value};
use exact_plan_kernel_helpers::bridge;
use std::collections::BTreeSet;

pub(crate) type Tuples = BTreeSet<u32>;
type Pin = (Option<ArmsId>, Code);
type Lowered<T> = Result<T, String>;
type ResolvedStyle = (StyleProps, Vec<Box<str>>);
type InkOwner<'a> = (&'a BindingsRow, &'a Value);

pub(crate) fn pin(b: &BindingsRow) -> bool {
    b.kind == BindingKind::Style && b.id == StyleId::Mode as u16
}

pub(crate) fn literal(plan: &Plan, code: Code) -> Option<String> {
    let key = (code.offset, code.len);
    if let Some(value) = plan.facts.mode_literals.borrow().get(&key) {
        return value.clone();
    }
    let value = literal_value(plan, code);
    plan.facts
        .mode_literals
        .borrow_mut()
        .insert(key, value.clone());
    value
}

fn literal_value(plan: &Plan, code: Code) -> Option<String> {
    let body = lowering::lower(plan, code).ok()?;
    let lowering::Expr::Text(pin) = body.value else {
        return None;
    };
    body.writes.is_empty().then_some(pin)
}

pub(crate) fn changing(plan: &Plan) -> bool {
    *plan.facts.changing_mode.get_or_init(|| {
        plan.bindings
            .iter()
            .any(|b| pin(&b) && literal(plan, b.expr).is_none())
    })
}

pub(crate) fn retained(plan: &Plan) -> bool {
    changing(plan) || crate::window_mode::enabled(plan)
}

pub(crate) fn parent(plan: &Plan, node: &exact_plan::NodesRow) -> Option<NodesId> {
    dom_parent(plan, node.parent, node.arm)
}

pub(crate) fn dom_parent(
    plan: &Plan,
    mut at: Option<NodesId>,
    mut arm: Option<ArmsId>,
) -> Option<NodesId> {
    while let (None, Some(id)) = (at, arm) {
        let region = plan.region(plan.arm(id).region);
        (at, arm) = (region.parent, region.arm);
    }
    at
}

/// Whether the node is a text among the runs of another one, also as the root of a component
/// that a paragraph calls. A body has calls either in paragraphs alone or in boxes alone.
pub(crate) fn run(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    let text = |id: NodesId| plan.node(id).node_type == exact_kernel_style::NodeType::Text as u8;
    if node.node_type != exact_kernel_style::NodeType::Text as u8 {
        return false;
    }
    match parent(plan, node) {
        Some(id) => text(id),
        None if plan.component_uses.is_empty() => false,
        None => {
            let mut index = Default::default();
            let mounts: exact_core_plan::Mounts<'_> =
                exact_core_plan::Mounts::new(plan, &mut index);
            let nearest = mounts.ancestors_until(None, node.arm, None, |_, _, _| true);
            nearest.into_iter().any(text)
        }
    }
}

/// Walk plan parents, crossing an arm through its region's parent.
pub(crate) fn ancestry<'a>(
    plan: &'a Plan,
    site: Option<NodesId>,
) -> impl Iterator<Item = NodesId> + 'a {
    std::iter::successors(site, |id| parent(plan, &plan.node(*id)))
}

fn chain(plan: &Plan, site: NodesId) -> Vec<Pin> {
    let mut pins = Vec::new();
    for site in ancestry(plan, Some(site)) {
        let node = plan.node(site);
        let bindings = crate::plan::bindings(plan, &node);
        pins.extend(bindings.filter(pin).map(|b| (node.arm, b.expr)));
    }
    pins.reverse();
    pins
}

pub(crate) fn fixed_pin(plan: &Plan, site: NodesId) -> bool {
    chain(plan, site)
        .iter()
        .all(|&(_, code)| literal(plan, code).is_some())
}

pub(crate) fn folded(plan: &Plan, site: NodesId) -> Option<u32> {
    let pins = chain(plan, site);
    if crate::window_mode::varies(plan, &pins) {
        return None;
    }
    pins.into_iter().try_fold(0, |base, (_, code)| {
        bridge::pinned(plan, &literal(plan, code)?, base)
    })
}

pub(crate) fn control_tuples(plan: &Plan, site: NodesId) -> Tuples {
    folded(plan, site).map_or_else(
        || (0..bridge::tuples(plan)).collect(),
        |tuple| [tuple].into(),
    )
}

pub(crate) fn has_pin(plan: &Plan, site: NodesId) -> bool {
    style(plan, &plan.node(site), StyleId::Mode).is_some()
}

pub(crate) fn inputs(plan: &Plan, site: NodesId) -> Vec<Code> {
    let own = (has_pin(plan, site) && !attached(plan, site)).then_some(site);
    own.into_iter()
        .chain(attached_children(plan, site))
        .flat_map(|id| chain(plan, id))
        .map(|(_, code)| code)
        .collect()
}

/// A pin with fixed DOM membership can publish its tuple alongside its parent.
/// A covered parent can gain its first children when the route is revealed.
fn can_attach_children(plan: &Plan, parent: NodesId) -> bool {
    let (_, regions) = plan.children(Some(parent), plan.node(parent).arm);
    has_pin(plan, parent) && regions.is_empty() && folded(plan, parent).is_none()
}

pub(crate) fn attached(plan: &Plan, site: NodesId) -> bool {
    let node = plan.node(site);
    has_pin(plan, site)
        && node
            .parent
            .is_some_and(|parent| can_attach_children(plan, parent))
        && !crate::active::events::form(plan, &node)
}

pub(crate) fn attached_children(plan: &Plan, site: NodesId) -> Vec<NodesId> {
    if !has_pin(plan, site) {
        return Vec::new();
    }
    plan.nodes_at(Some(site), plan.node(site).arm)
        .map(|(id, _)| NodesId(id as u32))
        .filter(|&id| attached(plan, id))
        .collect()
}

pub(crate) fn paint(node: &str, tuple: &str, guard: &str) -> String {
    format!("if({guard}{node}.getAttribute('data-exact-mode')!=={tuple}){node}.setAttribute('data-exact-mode',{tuple});")
}

pub(crate) fn child_runtime(window: bool) -> String {
    let (own, child) = if window {
        (
            "  if(row.mode&&row.mode!==node._row?.mode)mountPin(node,row.mode);\n  if(!row.pins||row.pins===node._row?.pins)return;\n",
            "if(child)mountPin(child,tuple);".into(),
        )
    } else {
        ("", paint("child", "tuple", "child&&"))
    };
    format!(
        "function pinChildren(node,row){{\n{own}{}    {child}\n  }}\n}}\n",
        include_str!("mode-children.js")
    )
}

pub(crate) fn words(plan: &Plan, mut tuple: u32) -> Vec<String> {
    let mut words = Vec::new();
    for axis in plan.axes.iter().rev() {
        let values: Vec<_> = plan.str(axis.values).split('|').collect();
        let value = values[tuple as usize % values.len()];
        words.push(format!("{}={value}", plan.str(axis.name)));
        tuple /= values.len() as u32;
    }
    words.reverse();
    words
}

fn compose_at(
    plan: &Plan,
    scope: &Scope,
    pins: &[Pin],
    base: u32,
    tuples: &mut Tuples,
    indexed: bool,
) -> Lowered<String> {
    let Some((&(owner, code), rest)) = pins.split_first() else {
        tuples.insert(base);
        return Ok(if indexed {
            base.to_string()
        } else {
            quote(&words(plan, base).join(" "))
        });
    };
    let invalid = || "mode pin needs a declared axis and value in every arm".to_owned();
    let mut choices = scope.owner(plan, owner)?.typed_choices();
    choices.finite_items = true;
    let (js, traps) = finite(plan, code, &choices, &mut |value| {
        if matches!(value, Value::Option(None)) {
            return compose_at(plan, scope, rest, base, tuples, indexed);
        }
        let next = bridge::pinned(plan, value.as_str().ok_or_else(invalid)?, base);
        let next = next.ok_or_else(invalid)?;
        compose_at(plan, scope, rest, next, tuples, indexed)
    })?;
    if !traps {
        return Ok(js);
    }
    let fallback = compose_at(plan, scope, rest, base, tuples, indexed)?;
    Ok(format!(
        "(()=>{{try{{return {js}}}catch{{return {fallback}}}}})()"
    ))
}

pub(crate) fn compose(plan: &Plan, site: NodesId, scope: &Scope) -> Lowered<(String, Tuples)> {
    let mut tuples = Tuples::new();
    let pins = chain(plan, site);
    if !crate::window_mode::varies(plan, &pins) {
        return compose_at(plan, scope, &pins, 0, &mut tuples, false).map(|js| (js, tuples));
    }
    let choices = (0..bridge::tuples(plan))
        .map(|base| compose_at(plan, scope, &pins, base, &mut tuples, true))
        .collect::<Lowered<Vec<_>>>()?;
    Ok((format!("[{}]", choices.join(",")), tuples))
}

// A boundary writes its scoped expression. Descendants need only its
// possible tuples, which are independent of the current row bindings.
pub(crate) fn view_mode(plan: &Plan, site: NodesId, scope: &Scope) -> Lowered<(String, Tuples)> {
    let Some(owner) = ancestry(plan, Some(site)).find(|&id| has_pin(plan, id)) else {
        return compose(plan, site, scope);
    };
    if owner != site {
        if let Some(tuples) = plan.facts.mode_tuples.borrow().get(&owner.0) {
            return Ok((String::new(), tuples.clone()));
        }
    }
    let value = compose(plan, site, scope)?;
    plan.facts
        .mode_tuples
        .borrow_mut()
        .insert(owner.0, value.1.clone());
    Ok(value)
}

pub(crate) fn read(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    tuple: u32,
) -> Lowered<ResolvedStyle> {
    let mut style = StyleProps::default();
    if bridge::unsets(b.id, value) {
        return Ok((style, Vec::new()));
    }
    let previous = bridge::set_tuple(tuple);
    let (result, names) = exact_kernel_style::style::theme::recorded(|| {
        let companion = match StyleId::from_bit(b.id.into()) {
            Some(StyleId::Rotate) => Some(StyleId::RotateAxis),
            Some(StyleId::Translate) => Some(StyleId::TranslatePercent),
            _ => None,
        };
        if let Some(row) = companion {
            let other = BindingsRow {
                id: row as u16,
                ..*b
            };
            bridge::set_binding_style(&mut style, &other, value, plan)?;
        }
        // The page paints a press as `scale`, but only the press's own row reads a number token.
        if b.id == StyleId::PressScale as u16 {
            let scale = BindingsRow {
                id: StyleId::Scale as u16,
                ..*b
            };
            let token = |text| exact_kernel_style::style::space::scale(text).is_none();
            if !value.as_str().is_some_and(token) {
                return bridge::set_binding_style(&mut style, &scale, value, plan);
            }
            bridge::set_binding_style(&mut style, b, value, plan)?;
            let factor = Value::Number(style.press_scale.into());
            return bridge::set_binding_style(&mut style, &scale, &factor, plan);
        }
        bridge::set_binding_style(&mut style, b, value, plan)
    });
    bridge::set_tuple(previous);
    result.map(|_| (style, names)).map_err(|e| match e {
        bridge::BridgeError::Style(exact_kernel_style::StyleValueError::BadEnv {
            style,
            refusal,
        }) => {
            format!("{}={:?}: {}", style.name(), value.text(), refusal.reason())
        }
        bridge::BridgeError::Style(exact_kernel_style::StyleValueError::BadComparison {
            style,
            reason,
        }) => {
            format!("{}={:?}: {reason}", style.name(), value.text())
        }
        _ => format!("{e:?}"),
    })
}

/// Whether a site starts another mode or scheme. Its first paint can have an inline colour that
/// its live row lacks, and only a `style` of that row replaces the one in the document.
pub(crate) fn boundary(plan: &Plan, site: NodesId) -> bool {
    let scheme = || style(plan, &plan.node(site), StyleId::ColorScheme).is_some();
    !plan.theme.is_empty() && (has_pin(plan, site) || scheme())
}

#[derive(Clone, Default)]
pub(crate) struct Ink {
    pub reads: bool,
    pub pin: bool,
    pub carries: bool,
    pub resets: bool,
    pub slots: Tuples,
}

pub(crate) fn style(plan: &Plan, node: &exact_plan::NodesRow, id: StyleId) -> Option<BindingsRow> {
    style_binding(plan, node, id).map(|binding| plan.binding(binding))
}

pub(crate) fn style_binding(
    plan: &Plan,
    node: &exact_plan::NodesRow,
    id: StyleId,
) -> Option<exact_plan::BindingsId> {
    node.bindings
        .iter()
        .filter(|binding| {
            let b = plan.binding(*binding);
            b.kind == BindingKind::Style && b.id == id as u16
        })
        .last()
}

pub(crate) fn token_index(plan: &Plan, name: &str) -> Option<usize> {
    plan.theme.iter().position(|t| plan.str(t.name) == name)
}

fn ink_token(plan: &Plan, binding: &BindingsRow, scope: &Scope) -> Option<bool> {
    let mut kind = None;
    let _ = finite(plan, binding.expr, scope, &mut |value| {
        for name in read(plan, binding, value, 0)?.1 {
            kind = kind.max(token_index(plan, &name).map(|i| plan.theme[i].slices.len != 0));
        }
        Ok(String::new())
    });
    kind
}

pub(crate) fn ink_reach(plan: &Plan) -> Lowered<Vec<Ink>> {
    let mut reach = vec![Ink::default(); plan.nodes.len()];
    if plan.theme.is_empty() {
        return Ok(reach);
    }
    let mut colors = vec![None; plan.nodes.len()];
    let mut index = Default::default();
    let mounts: exact_core_plan::Mounts<'_> = exact_core_plan::Mounts::new(plan, &mut index);
    for (site, node) in plan.nodes.iter().enumerate() {
        let pin = style(plan, &node, StyleId::Mode).is_some();
        let scheme = style(plan, &node, StyleId::ColorScheme).is_some();
        if !pin && !scheme || !crate::regions::included(plan, node.parent, node.arm) {
            continue;
        }
        let path: Vec<_> = mounts
            .ancestors(&node)
            .into_iter()
            .filter_map(|id| {
                let ancestor = plan.node(id);
                let binding = style(plan, &ancestor, StyleId::TextColor)?;
                let token = colors[id.0 as usize].get_or_insert_with(|| {
                    let scope = Scope::in_body(plan, ancestor.arm).checking_colors();
                    ink_token(plan, &binding, &scope)
                });
                Some((id, *token))
            })
            .collect();
        let Some(sliced) = path.iter().filter_map(|(_, token)| *token).max() else {
            continue;
        };
        let varies = pin && sliced;
        if !scheme && !varies {
            continue;
        }
        let tuples = varies
            .then(|| compose(plan, NodesId(site as u32), &Scope::at_arm(plan, node.arm)))
            .transpose()?
            .map_or_else(Tuples::new, |(_, set)| set);
        // The same declaration can have several parents. Only a color below a
        // theme token needs to clear that token when it supplies a fixed color.
        let several = path.len() > 1;
        for (ancestor, token) in path {
            let demand = &mut reach[ancestor.0 as usize];
            demand.resets = demand.resets
                || several
                    && mounts
                        .ancestors(&plan.node(ancestor))
                        .iter()
                        .any(|id| colors[id.0 as usize].flatten().is_some());
            demand.carries |= token.is_some();
            if demand.carries || demand.resets {
                demand.slots.extend(&tuples);
            }
        }
        reach[site].reads = true;
        reach[site].pin = varies;
    }
    Ok(reach)
}

impl Ink {
    // Preserve the unevaluated colour for the tuples used below this declaration.
    pub(crate) fn color(
        &self,
        plan: &Plan,
        ink: &str,
        css: String,
        owner: Option<InkOwner>,
    ) -> Lowered<String> {
        let mut css = match (css.as_str(), owner) {
            ("color:inherit;" | "color:unset;", _) if self.reads => {
                return Ok(format!("color:var({ink},inherit);"))
            }
            ("color:inherit;" | "color:unset;", _) => return Ok(css),
            (_, Some(_)) if self.carries => {
                let value = css
                    .strip_prefix("color:")
                    .ok_or("expected a colour declaration")?;
                format!("{ink}:{value}color:var({ink});")
            }
            (_, None) if self.resets => format!("{css}{ink}:initial;"),
            _ => return Ok(css),
        };
        for &tuple in &self.slots {
            let value = if let Some((binding, value)) = owner {
                let (_, names) = read(plan, binding, value, tuple)?;
                crate::dial::print(plan, binding, value, tuple, &names, |style| {
                    styles::value(style, StyleId::TextColor, styles::Printer::Color, plan)
                })?
            } else {
                "initial".into()
            };
            css.push_str(&format!("{ink}-{tuple}:{value};"));
        }
        Ok(css)
    }
}

pub(crate) fn boundary_ink(
    plan: &Plan,
    tuples: &Tuples,
    ink: &str,
    fallback: &str,
    census: &mut Census,
) -> String {
    census.ink_order = "<style data-exact-layers>@layer exact-host;</style>";
    let selector = format!("[data-exact-ink={fallback}]");
    let rule = format!("@layer exact-host{{{selector}{{color:var({ink},{fallback})}}}}");
    census.mode_css.insert((selector, plan.theme.len()), rule);
    let alias = |tuple| format!("{ink}:var({ink}-{tuple})");
    if tuples.len() == 1 {
        return alias(*tuples.first().unwrap()) + ";";
    }
    for &tuple in tuples {
        let word = quote(&words(plan, tuple).join(" "));
        let selector = format!("[data-exact-ink][data-exact-mode={word}]");
        let rule = format!("{selector}{{{}}}", alias(tuple));
        census.mode_css.insert((selector, plan.theme.len()), rule);
    }
    String::new()
}

pub(crate) struct Declaration {
    pub text: String,
    pub root_height: bool,
    pub opaque_background: bool,
    pub sides: styles::Sides,
}

pub(crate) fn leaf(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    tuples: &Tuples,
    census: &mut Census,
) -> Lowered<(Declaration, bool)> {
    let first_tuple = *tuples.first().expect("a style has a tuple");
    let id = match StyleId::from_bit(b.id as u32).expect("validated style") {
        StyleId::PressScale => StyleId::Scale,
        id => id,
    };
    if let Some(text) = styles::offset(id, value) {
        let declaration = Declaration {
            text: text?,
            root_height: false,
            opaque_background: false,
            sides: Default::default(),
        };
        return Ok((declaration, false));
    }
    let (style, names) = read(plan, b, value, first_tuple)?;
    let follows = crate::dial::follows(plan, &names, tuples);
    let print = |tuple, names: &[Box<str>]| {
        crate::dial::print(plan, b, value, tuple, names, |style| {
            styles::own_declaration(style, id, plan)
        })
    };
    let sides = |style: &StyleProps| styles::row_sides(style, id, b.written);
    let mut first = Declaration {
        text: print(first_tuple, &names)?,
        root_height: styles::root_value(&style),
        opaque_background: id == StyleId::BackgroundColor && crate::ground::opaque(&style),
        sides: sides(&style),
    };
    census.local_insets |= plan.facts.local_insets.get();
    let Some(name) = names.first().filter(|_| tuples.len() > 1 || follows) else {
        crate::tint::apply(plan, id, &mut first.text);
        return Ok((first, !names.is_empty()));
    };
    let refuse = || {
        format!("style {} reads token {name:?} with different declaration shapes; give it one declaration shape in every tuple", id.name())
    };
    let window = crate::window_mode::enabled(plan);
    let mut arms = vec![(first_tuple, first.text.clone())];
    for &tuple in tuples.iter().skip(1) {
        let (other, others) = read(plan, b, value, tuple).map_err(|_| refuse())?;
        if first.root_height != styles::root_value(&other)
            || window
                && (styles::paired_shadow(&style) != styles::paired_shadow(&other)
                    || style.box_shadow.shadows().len() != other.box_shadow.shadows().len())
        {
            return Err(refuse());
        }
        first.sides |= sides(&other);
        arms.push((tuple, print(tuple, &others).map_err(|_| refuse())?));
    }
    census.local_insets |= plan.facts.local_insets.get();
    if !follows && arms.iter().all(|(_, css)| *css == first.text) {
        crate::tint::apply(plan, id, &mut first.text);
        return Ok((first, true));
    }
    // A role can color controls without defining its own input. Give fills a
    // separate variable that falls back to inheritance in those modes.
    let mixed = id == StyleId::AccentColor
        && crate::tint::enabled(plan)
        && arms.iter().any(|(_, css)| css.contains("--exact-accent"));
    let token = token_index(plan, name).ok_or_else(refuse)?;
    let row = &plan.theme[token];
    let property = styles::css_name(id);
    use exact_kernel_style::style::theme::Kind;
    let compound = value
        .as_str()
        .is_some_and(|text| text != &**name && text != format!("var(--{name})"));
    // One token may supply several font longhands, or a component of a
    // larger value. Those declarations cannot share the bare token's variable.
    let suffix = if compound {
        format!(
            "-{property}-{}",
            crate::chunk_api::digest(value.text().as_bytes())
        )
    } else if mixed || Kind::of(row.kind) == Some(Kind::Type) {
        format!("-{property}")
    } else {
        String::new()
    };
    // One pinned mode is no window mode, so its value has a variable of its own.
    let pinned = tuples.len() == 1
        && names
            .iter()
            .filter_map(|name| token_index(plan, name))
            .any(|i| plan.theme[i].slices.len != 0);
    let suffix = if pinned {
        format!("{suffix}-at-{first_tuple}")
    } else {
        suffix
    };
    let prefix = format!("{property}:");
    let (mut axes, mut stride) = (Vec::new(), 1);
    let slice = |t: usize| plan.theme_slices[row.slices.start as usize + t].value;
    for (i, axis) in plan.axes.iter().enumerate().rev() {
        let count = plan.str(axis.values).split('|').count();
        if tuples.len() > 1 && names.len() > 1
            || tuples.len() > 1
                && (0..row.slices.len as usize)
                    .any(|t| t / stride % count + 1 < count && slice(t) != slice(t + stride))
        {
            axes.push(i);
        }
        stride *= count;
    }
    let namespace = census.fragment_mode.as_deref().unwrap_or("--exact-mode-");
    let literal_window = census.literal_window.is_some() && !mixed;
    let var = if literal_window && token == 0 {
        format!("{namespace}{suffix}")
    } else {
        format!("{namespace}{token}{suffix}")
    };
    let mut fallback = String::new();
    for (tuple, css) in arms {
        let css = css.strip_prefix(&prefix).ok_or_else(refuse)?;
        let value = css.strip_suffix(';').ok_or_else(refuse)?;
        if value.contains(';') || styles::CSS_WIDE_KEYWORDS.contains(&value) {
            return Err(refuse());
        }
        if literal_window && tuple == first_tuple {
            fallback = format!(",{value}");
            continue;
        }
        let words = words(plan, tuple);
        let operator = if literal_window { "=" } else { "~=" };
        let selector: String = axes
            .iter()
            .rev()
            .map(|i| format!("[data-exact-mode{operator}{}]", quote(&words[*i])))
            .collect();
        // Every mode has this text, so the app's root declares it.
        let selector = if follows && selector.is_empty() {
            crate::dial::root(census).to_owned()
        } else if (census.fragment.is_some() || census.embed.is_some())
            && crate::window_mode::enabled(plan)
        {
            // In `@scope`, the bare selector matches only what is below the root. A shadow host
            // matches an attribute only in `:host()`.
            let host = crate::control_emission::optional(census.fragment.is_some(), || {
                format!(",:scope:host({selector})")
            });
            format!(":scope{selector},{selector}{host}")
        } else {
            selector
        };
        let rule = if mixed {
            let fill =
                crate::control_emission::choose(value.contains("--exact-accent"), "initial", value);
            format!("{selector}{{{var}:{value};{var}-fill:{fill}}}")
        } else {
            format!("{selector}{{{var}:{value}}}")
        };
        let old = census
            .mode_css
            .insert((format!("{selector}{suffix}"), token), rule.clone());
        if old.is_some_and(|old| old != rule) {
            return Err(refuse());
        }
    }
    first.text = format!("{property}:var({var}{fallback});");
    if mixed {
        first.text += &crate::tint::fill(&format!("var({var}-fill,inherit)"));
    } else {
        crate::tint::apply(plan, id, &mut first.text);
    }
    Ok((first, true))
}
