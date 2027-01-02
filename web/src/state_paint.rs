//! The rules of a control's states: hover, focus, press and disabled paint, hints and hit slop.
//! A distinct attribute name lets the browser skip rules for unrelated controls.
use super::styles::*;
use crate::control_emission::when;
use exact_kernel_style::StyleId;

/// Whether the colour of a field's hint can differ between fields or turns. The field then prints
/// it as a custom property, which its `::placeholder` rule reads.
pub(crate) fn changing_hint(plan: &crate::plan::Plan, b: &exact_plan::BindingsRow) -> bool {
    b.kind == exact_plan::BindingKind::Style
        && b.id == StyleId::PlaceholderColor as u16
        && crate::expr::constant(plan, b.expr, &Default::default()).is_none()
}

pub(crate) fn state_paint(
    plan: &crate::plan::Plan,
    site: usize,
    property: u16,
    choice: &str,
    selector: &str,
    css: &str,
) -> String {
    // State paint wins over inline base declarations. Plan order puts
    // keyboard focus above hover, then press above both.
    let declaration = css.trim_end_matches(';');
    let selector = state_selector(plan, site, property, selector);
    // A shared control can expand to hundreds of selectors. Reject an idle control
    // before matching its number. Keep relational selectors behind the number.
    let (press, state) = if selector == ":active" {
        (selector, "")
    } else {
        ("", selector)
    };
    format!(
        "{press}[data-exact-control-{site}]{choice}:not(:disabled,[aria-disabled=true]){state}{{{declaration}!important}}"
    )
}

/// `selector` as the element at `site` has the state: a world's canvas can have it for its box.
fn state_selector<'a>(
    plan: &crate::plan::Plan,
    site: usize,
    property: u16,
    selector: &'a str,
) -> &'a str {
    let world = plan
        .facts
        .worlds
        .admits(plan, &plan.node(exact_plan::NodesId(site as u32)));
    match selector {
        // The hidden field of an input method has the focus in place of its canvas.
        ":focus-visible" if plan.facts.worlds.types(site) => {
            ":is(:focus-visible,:has(>canvas[data-exact-world]:is(:focus-visible,[data-world-focused])))"
        }
        ":focus-visible" if world => {
            ":is(:focus-visible,:has(>canvas[data-exact-world]:focus-visible))"
        }
        ":active" if world && property == StyleId::Cursor as u16 => {
            ":has(>canvas[data-world-pressed])"
        }
        _ => selector,
    }
}

/// The rule of a row that `owner`'s state gives `site`, a child it names. The owner's part counts
/// for nothing in the cascade, so the child's own states win.
fn child_paint(
    plan: &crate::plan::Plan,
    owner: exact_plan::NodesId,
    site: usize,
    property: u16,
    selector: &str,
    css: &str,
) -> String {
    let declaration = css.trim_end_matches(';');
    let number = owner.0;
    let state = state_selector(plan, number as usize, property, selector);
    let holds = format!(":not(:disabled,[aria-disabled=true]){state}");
    let owner_box = format!("[data-exact-control-{number}]");
    let child = format!("[data-exact-control-{site}]");
    // A component in its own slot has elements of one number inside each other. Each child belongs
    // to the nearest.
    let nearest = if fills_itself(plan, owner) {
        format!(":not(:where({owner_box}{holds} {owner_box}:not({holds}) *))")
    } else {
        String::new()
    };
    format!(":where({owner_box}{holds}) {child}{nearest}{{{declaration}!important}}")
}

/// Whether `owner` is in the shared body of a component with a slot.
fn fills_itself(plan: &crate::plan::Plan, owner: exact_plan::NodesId) -> bool {
    let body = plan.arm_path(plan.node(owner).arm).last();
    body.is_some_and(|(arm, _)| {
        let mut slots = plan.component_slots.iter();
        slots.any(|slot| plan.component_defs[slot.def.0 as usize].arm == arm)
    })
}

/// Adds a rule of one block, into the last block when that has the same selector.
fn add_state_rule(rules: &mut String, rule: &str) {
    let (open, body) = rule.split_at(rule.find('{').expect("a rule has a block") + 1);
    let last = rules.rfind(open).map(|at| &rules[at + open.len()..]);
    if last.is_some_and(|last| last.find('}').is_some_and(|at| at + 1 == last.len())) {
        rules.pop();
        rules.push(';');
        rules.push_str(body);
    } else {
        rules.push_str(rule);
    }
}

/// The rules of `sites`, where controls whose rules differ only in their number share one copy.
/// An element has one number, so only the order within a control's own rules counts.
pub(crate) fn shared_control_paint<'a>(
    sites: impl Iterator<Item = (&'a usize, &'a String)>,
) -> String {
    let mut shared = std::collections::BTreeMap::<String, (&str, Vec<String>)>::new();
    for (site, rules) in sites {
        let owner = format!("[data-exact-control-{site}]");
        let (_, owners) = shared
            .entry(rules.replace(&owner, "&"))
            .or_insert((rules, Vec::new()));
        owners.push(owner);
    }
    let rules = shared
        .into_values()
        .map(|(rules, owners)| match &owners[..] {
            [_] => rules.to_owned(),
            _ => rules.replace(&owners[0], &format!(":is({})", owners.join(","))),
        });
    rules.collect()
}

/// Whether a button that can be disabled needs a disabled look from the page. A button drawn as a
/// plain box or as a header action has lost the browser's. An author's own disabled look replaces
/// this one, and an `opacity` written on the button is inline, so it wins.
pub(super) fn dims_disabled(
    plan: &crate::plan::Plan,
    site: usize,
    node: &exact_plan::NodesRow,
) -> bool {
    use super::props::has_prop;
    use exact_kernel_style::{NodeType, PropId};
    (node.node_type == NodeType::Pressable as u8
        || node.node_type == NodeType::Control as u8 && super::props::bar_action(plan, site))
        && !has_prop(plan, site, PropId::Href)
        && !has_prop(plan, site, PropId::DisabledStyled)
        && can_disable(plan, site, node)
}

fn can_disable(plan: &crate::plan::Plan, site: usize, node: &exact_plan::NodesRow) -> bool {
    use super::props::has_prop;
    use exact_kernel_style::PropId;
    let grouped = || {
        crate::mode::ancestry(plan, crate::mode::parent(plan, node)).any(|id| {
            let site = id.0 as usize;
            has_prop(plan, site, PropId::Disabled)
                && super::props::literal(plan, site, PropId::SemanticTag).as_deref()
                    == Some("fieldset")
        })
    };
    has_prop(plan, site, PropId::Disabled) || grouped()
}

// The plan orders looks by node, then state (LLP 1121 D8).
fn looks_at(plan: &exact_plan::Plan, site: usize) -> impl Iterator<Item = &exact_plan::LooksRow> {
    let first = plan
        .looks
        .partition_point(|look| (look.node.0 as usize) < site);
    plan.looks[first..]
        .iter()
        .take_while(move |look| look.node.0 as usize == site)
}

pub(crate) fn press_styles(
    plan: &exact_plan::Plan,
    site: usize,
) -> impl Iterator<Item = exact_plan::BindingsId> + '_ {
    looks_at(plan, site)
        .filter(|look| look.held() == 3)
        .flat_map(|look| look.bindings.iter())
}

/// Whether every button that can be disabled takes this look, with no hover or focus look beside
/// it, so that one default serves them all. An embedded view can stand beside buttons of the page
/// around it, and a block menu disables buttons of its own.
pub(super) fn dims_alike(plan: &crate::plan::Plan, census: &crate::census::Census) -> bool {
    let own_look = |(site, node): (usize, exact_plan::NodesRow)| {
        plan.count_shared_visits(1);
        crate::expr::dataset::block_handles(plan, site) == Ok(true)
            || can_disable(plan, site, &node)
                && super::nodes::plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "button")
                && (!dims_disabled(plan, site, &node) || looks_at(plan, site).next().is_some())
    };
    let alike = &plan.facts.view.dims_alike;
    census.fragment.is_none()
        && census.embed.is_none()
        && *alike.get_or_init(|| !plan.view_nodes().any(own_look))
}

pub(crate) fn control_paint(
    plan: &crate::plan::Plan,
    census: &mut crate::census::Census,
) -> Result<(), (usize, String)> {
    use exact_plan::Value::Number;
    let paint = |census: &mut crate::census::Census,
                 site: usize,
                 owner: Option<exact_plan::NodesId>,
                 selector: &str,
                 b: exact_plan::BindingsRow| {
        let value = crate::expr::constant(plan, b.expr, &Default::default())
            .ok_or_else(|| (site, format!("a literal {selector} style")))?;
        // Contract divides a pressed scale by the element's own; the `scale` property takes the product.
        let own = (b.id == StyleId::PressScale as u16)
            .then(|| exact_plan::NodesId(site as u32))
            .and_then(|id| crate::mode::style(plan, &plan.node(id), StyleId::Scale))
            .and_then(|own| crate::expr::constant(plan, own.expr, &Default::default()));
        let value = match (&value, own) {
            (Number(press), Some(Number(own))) => Number(press * own),
            (Number(press), Some(own)) => {
                match own
                    .as_str()
                    .and_then(exact_kernel_style::style::space::scale)
                {
                    Some([x, y]) => {
                        let [x, y] = [x, y].map(|n| (press * f64::from(n)) as f32);
                        exact_plan::Value::str(&format!("{x} {y}"))
                    }
                    None => value,
                }
            }
            _ => value,
        };
        let tuples = crate::mode::control_tuples(plan, exact_plan::NodesId(site as u32));
        let (css, _) =
            crate::mode::leaf(plan, &b, &value, &tuples, census).map_err(|why| (site, why))?;
        census.sides |= css.sides;
        if selector == "::before" {
            let (_, length) = css
                .text
                .split_once(':')
                .ok_or_else(|| (site, "an explicit button gutter".to_owned()))?;
            return Ok(Some(length.trim_end_matches(';').to_owned()));
        }
        let rule = census.control_paint.entry(site).or_default();
        if selector == "::placeholder" {
            rule.push_str(&format!(
                "[data-exact-control-{site}]{selector}{{{}opacity:1}}",
                css.text
            ));
        } else {
            // Only the wrapper paints the authored focus ring.
            if owner.is_none()
                && selector == ":focus-visible"
                && b.id == StyleId::OutlineStyle as u16
                && !matches!(value.as_str(), Some("none" | "hidden"))
                && plan
                    .facts
                    .worlds
                    .admits(plan, &plan.node(exact_plan::NodesId(site as u32)))
            {
                let ring = if plan.facts.worlds.types(site) {
                    ":is(:focus-visible,[data-world-focused]){outline:none}"
                } else {
                    ":focus-visible{outline:none}"
                };
                rule.push_str(&format!(
                    "[data-exact-control-{site}]>canvas[data-exact-world]{ring}"
                ));
            }
            if !css.text.is_empty() {
                let css = match owner {
                    Some(owner) => child_paint(plan, owner, site, b.id, selector, &css.text),
                    None => state_paint(plan, site, b.id, "", selector, &css.text),
                };
                add_state_rule(rule, &css);
            }
        }
        Ok(None)
    };
    // Keep each closing animation and each owner named by a child's selector addressable.
    let mut separate: std::collections::BTreeSet<_> =
        census.control_paint.keys().copied().collect();
    // Of the elements that name one child, the nearest wins, so its rules are last.
    let mut looks: Vec<_> = plan.looks.iter().zip(plan.look_owners()).collect();
    looks.sort_by_key(|(look, _)| (look.node.0, std::cmp::Reverse(look.up()), look.held()));
    for (look, owner) in looks {
        let site = look.node.0 as usize;
        // A split page keeps no rows of the nodes that are not on it.
        if look.bindings.len == 0 {
            continue;
        }
        let selector = match look.held() {
            1 => ":hover",
            2 => ":focus-visible",
            _ if look.follows_controls() => ":has(:active)",
            _ => ":active",
        };
        let owner = owner.ok_or_else(|| (site, "an element whose state shows it".into()))?;
        let owner = Some(owner).filter(|_| look.up() != 0);
        if let Some(owner) = owner {
            // The rules find it by its number, which this entry has it print.
            separate.insert(owner.0 as usize);
            census.control_paint.entry(owner.0 as usize).or_default();
        }
        // After a tap, a touch screen leaves `:hover` on the control until the next one.
        let hover = when(selector == ":hover");
        let open = hover("@media (any-hover:hover){");
        census.control_paint.entry(site).or_default().push_str(open);
        for id in look.bindings.iter() {
            paint(census, site, owner, selector, plan.binding(id))?;
        }
        census
            .control_paint
            .entry(site)
            .or_default()
            .push_str(hover("}"));
    }
    let mut choices = std::collections::BTreeMap::<_, Vec<_>>::new();
    for (site, node) in plan.view_nodes() {
        if dims_disabled(plan, site, &node) && !dims_alike(plan, census) {
            let rule = census.control_paint.entry(site).or_default();
            rule.push_str(&format!(
                ":disabled[data-exact-control-{site}]{{opacity:.45}}"
            ));
        }
        let mut slop = std::collections::BTreeMap::new();
        // Ease a press as iOS does. `:where` lets the element's own `transition` win.
        let mut eased: Vec<String> = Vec::new();
        let ease = |eased: &mut Vec<String>, property: StyleId| {
            if !matches!(property, StyleId::Scale | StyleId::Opacity) {
                return;
            }
            let row = format!("{} .12s ease-out", css_name(property));
            if !eased.contains(&row) {
                eased.push(row);
            }
        };
        for id in press_styles(plan, site) {
            ease(
                &mut eased,
                StyleId::from_bit(plan.binding(id).id.into()).expect("a validated style"),
            );
        }
        for mut b in crate::plan::bindings(plan, &node) {
            if b.kind == exact_plan::BindingKind::Style {
                if b.id == StyleId::Appearance as u16
                    && super::props::literal(plan, site, exact_kernel_style::PropId::Type)
                        .as_deref()
                        == Some("number")
                    && crate::expr::constant(plan, b.expr, &Default::default())
                        .is_some_and(|v| matches!(v.as_str(), Some("textfield" | "none")))
                {
                    let rule = census.control_paint.entry(site).or_default();
                    for part in ["inner", "outer"] {
                        rule.push_str(&format!("input[data-exact-control-{site}][type=number]::-webkit-{part}-spin-button{{-webkit-appearance:none;margin:0}}"));
                    }
                }
                if let Some((selector, property)) = StyleId::from_bit(b.id.into()).and_then(part) {
                    ease(&mut eased, property);
                    if changing_hint(plan, &b) {
                        // Without a colour, `revert` gives the browser's own hint back.
                        census.control_paint.entry(site).or_default().push_str(&format!(
                            "[data-exact-control-{site}]{selector}{{color:var({},revert);opacity:1}}",
                            css_name(StyleId::PlaceholderColor)
                        ));
                        continue;
                    }
                    if crate::bindings::styles::live_choice(plan, &b) {
                        // Group matching expressions so each number has few choices. The
                        // template still selects each declaration by its property and digest.
                        census.control_paint.entry(site).or_default();
                        if property == StyleId::Cursor {
                            // A canvas can own the press.
                            separate.insert(site);
                        } else {
                            choices
                                .entry(site)
                                .or_default()
                                .push((b.id, plan.code(b.expr)));
                        }
                        continue;
                    }
                    b.id = super::styles::part_row(b.id, property);
                    if let Some(length) = paint(census, site, None, selector, b)? {
                        slop.insert(property, length);
                    }
                }
            } else if super::props::dataset(&b) {
                for (property, value) in
                    crate::expr::dataset::surface_parts(plan, b.expr).map_err(|why| (site, why))?
                {
                    if property == contract_lower::dataset::FRAME_SIZING {
                        census.frame_sizing.record(plan, site, &node);
                        continue;
                    }
                    super::props::surface_paint(plan, census, site, b, property, value)
                        .map_err(|why| (site, why))?;
                }
            }
        }
        if !eased.is_empty() {
            let rule = census.control_paint.entry(site).or_default();
            rule.push_str(&format!(
                "@media (prefers-reduced-motion:no-preference){{:where([data-exact-control-{site}]){{transition:{}}}}}",
                eased.join(",")
            ));
        }
        if !slop.is_empty() {
            use StyleId::{PaddingBottom, PaddingLeft, PaddingRight, PaddingTop};
            let [top, right, bottom, left] = [PaddingTop, PaddingRight, PaddingBottom, PaddingLeft]
                .map(|side| slop.get(&side).map_or("0px", String::as_str));
            let (tag, _) = super::nodes::plan_element(plan, &node).map_err(|why| (site, why))?;
            if tag != "button" || top != bottom || left != right {
                return Err((site, "a button with symmetric hit slop".into()));
            }
            let owner = format!("[data-exact-control-{site}]");
            // A visible hint ignores pointer input and can use ::before for blur.
            let gutter = crate::control_emission::pick(
                census.tooltips.show_shortcuts && material_hint(plan, site),
                ":not([data-tooltip-shortcut])",
            );
            // Absolute 100% spans the padding box. Inherit the border widths
            // and add the gutter without changing layout or covering children.
            census.control_paint.entry(site).or_default().push_str(&format!(
                r#":where({owner}){{position:relative;isolation:isolate}}{owner}{gutter}::before{{content:"";position:absolute;z-index:-1;top:50%;left:50%;translate:-50% -50%;width:100%;height:100%;box-sizing:content-box;border:inherit;border-color:transparent;padding:{top} {left}}}"#
            ));
        }
    }
    // A shared number lets the browser match one selector even for a long list of controls.
    let mut first = std::collections::BTreeMap::new();
    census.control_paint.retain(|&site, rules| {
        if separate.contains(&site) {
            return true;
        }
        let owner = format!("[data-exact-control-{site}]");
        let key = (rules.replace(&owner, "&"), choices.remove(&site));
        let number = *first.entry(key).or_insert(site);
        if site == number {
            return true;
        }
        census.control_aliases.insert(site, number);
        false
    });
    Ok(())
}
