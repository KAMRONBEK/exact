//! Build-time selection of the optional browser role keys (LLP 1172.011 E6).
use crate::events::Template;
use crate::{expr, plan::Plan, projection::props};
use exact_kernel_style::{NodeType, PropId, RoleAxis, ROLE_KEYS};
use exact_plan::{ArmsId, NodesId};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
pub(crate) struct Selection {
    pub(crate) script: Option<Script>,
    pub(crate) authored: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keys {
    Tabs,
    Guarded,
    /// Only panel links require roving focus. Other fixed lists keep native Tab order.
    Panels,
    Roving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Script {
    pub(crate) keys: Option<Keys>,
    pub(crate) press: bool,
    /// Close an automatic menu popover when Tab leaves it.
    pub(crate) menu: bool,
    pub(crate) fieldset: bool,
}

impl Selection {
    /// The groups with authored keys that the arrow keys of `script` must leave alone.
    pub(crate) fn marks(&self, script: Option<Script>) -> BTreeSet<u32> {
        script
            .and_then(|script| script.keys)
            .map(|_| self.authored.clone())
            .unwrap_or_default()
    }
}

pub(crate) fn select(plan: &Plan) -> Selection {
    let mut all = select_arms(plan, plan.facts.route_arms.clone().unwrap_or_default());
    all.authored = all.marks(all.script);
    all
}

fn values(plan: &Plan, site: usize, prop: PropId) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if let Some(binding) = props::binding(plan, site, prop) {
        let mut scope = expr::Scope::at_arm(plan, plan.node(exact_plan::NodesId(site as u32)).arm);
        scope.finite_items = true;
        scope.validate_only = prop != PropId::AccessibilityRole;
        let _ = expr::finite(plan, binding.expr, &scope, &mut |value| {
            if let Some(name) = value.as_str() {
                names.insert(name.to_owned());
            }
            Ok(String::new())
        });
    }
    names
}

#[derive(Clone, Default, Eq, Ord, PartialEq, PartialOrd)]
struct MemberPath {
    returns: Vec<(Option<NodesId>, Option<ArmsId>)>,
    owners: Vec<usize>,
    owned: bool,
    varying: bool,
    in_fieldset: bool,
    inherits: bool,
}

struct Owner {
    site: NodesId,
    shared: bool,
    changing: bool,
    in_fieldset: bool,
}

pub(crate) fn select_arms(plan: &Plan, mut arms: BTreeMap<u32, usize>) -> Selection {
    if !crate::plan::has_prop(plan.bindings.iter(), PropId::AccessibilityRole)
        && !crate::plan::has_prop(plan.bindings.iter(), PropId::AccessibilityElementsHidden)
    {
        return Selection::default();
    }
    let mut lists = BTreeMap::new();
    let mut panel_sites = BTreeSet::new();
    let mut mounted_ids = BTreeSet::new();
    let mut members = Vec::new();
    let mut authored = BTreeSet::new();
    for &(id, arm) in expr::constant_guards(plan) {
        arms.entry(id).or_insert(arm);
    }
    let mut guarded = plan.unselected();
    guarded.facts.route_arms = (!arms.is_empty()).then_some(arms);
    let press = crate::press_keys::selected(&guarded);
    for (id, node) in plan.nodes.iter().enumerate() {
        let button = node.node_type == NodeType::Control as u8
            || node.node_type == NodeType::Pressable as u8;
        let focusable = button
            || node.node_type == NodeType::TextInput as u8
            || node.node_type == NodeType::Text as u8 && props::has_prop(plan, id, PropId::Href);
        if (!focusable && !props::has_prop(plan, id, PropId::AccessibilityRole))
            || !crate::regions::included(&guarded, node.parent, node.arm)
        {
            continue;
        }
        let roles = values(&guarded, id, PropId::AccessibilityRole);
        if roles.contains("tabpanel") {
            panel_sites.insert(id);
            // A mounted reference may name a panel in a different conditional arm.
            if plan.facts.mounted_refs {
                mounted_ids.extend(values(&guarded, id, PropId::Id));
            }
        }
        let handles_keys = node.handlers.iter().any(|h| {
            crate::active::events::admit(plan.handler(h).event)
                .is_ok_and(|row| matches!(row.dom, "keydown" | "keyup" | "keypress"))
        });
        if roles
            .iter()
            .any(|r| r == "toolbar" || ROLE_KEYS.iter().any(|k| k.role == r))
        {
            if handles_keys && !roles.contains("toolbar") {
                authored.insert(id as u32);
            }
            lists.insert(id as u32, roles);
        } else if focusable {
            members.push((id, roles, handles_keys, button));
        }
    }
    let controls_panel = |site| {
        !panel_sites.is_empty()
            && values(&guarded, site, PropId::AccessibilityControls)
                .iter()
                .flat_map(|names| names.split_ascii_whitespace())
                .any(|name| {
                    mounted_ids.contains(name)
                        || props::idref::target_site(plan, Some(site), name)
                            .is_ok_and(|target| panel_sites.contains(&target))
                })
    };
    let fieldsets = guarded.disabled_fieldsets();
    let mut legends = BTreeSet::new();
    for &group in fieldsets {
        let group = NodesId(group);
        if let Some((id, _)) = plan
            .nodes_at(Some(group), plan.node(group).arm)
            .find(|(id, _)| props::direct(plan, *id, PropId::SemanticTag) == Some("legend"))
        {
            legends.insert(NodesId(id as u32));
        }
    }
    let mut callers = BTreeMap::<ArmsId, Vec<_>>::new();
    let mut outlets = BTreeMap::<_, Vec<_>>::new();
    if !fieldsets.is_empty() {
        for slot in &plan.component_slots {
            if crate::regions::included(&guarded, slot.parent, slot.arm) {
                outlets
                    .entry(slot.def)
                    .or_default()
                    .push((slot.parent, slot.arm));
            }
        }
        for site in &plan.component_uses {
            let root = plan.component_def(site.def).arm;
            let arm = plan.caller_arm(site);
            if crate::regions::included(&guarded, site.parent, arm) {
                callers.entry(root).or_default().push((site.parent, arm));
            }
        }
    }
    let mut panels = BTreeSet::new();
    let mut roving = BTreeSet::new();
    let mut held = BTreeSet::new();
    let mut fieldset = false;
    // A single fixed menu item has no arrow destination.
    let mut seen_menus = BTreeSet::new();
    let mut paths = Vec::new();
    let mut owners = Vec::new();
    for (id, roles, handles_keys, button) in members {
        let has = |prop| props::binding(plan, id, prop).is_some();
        let indexed = has(PropId::TabIndex);
        let node = plan.node(NodesId(id as u32));
        let mut seen = BTreeMap::new();
        paths.push((
            node.parent,
            node.arm,
            MemberPath {
                owned: !button,
                ..Default::default()
            },
        ));
        while let Some((at, arm, mut path)) = paths.pop() {
            let parent = crate::mode::dom_parent(plan, at, arm);
            let mut child = None;
            for parent in crate::mode::ancestry(plan, parent) {
                if fieldsets.contains(&parent.0) {
                    path.in_fieldset = true;
                    path.inherits |=
                        !has(PropId::Href) && child.is_none_or(|id| !legends.contains(&id));
                }
                child = Some(parent);
                // Only the nearest group owns the keys. Every surrounding menu holds focus.
                if let Some(groups) = lists.get(&parent.0) {
                    held.insert(parent.0);
                    if !path.owned {
                        path.owners.push(owners.len());
                        owners.push(Owner {
                            site: parent,
                            shared: arm != node.arm,
                            changing: path.varying || arm != plan.node(parent).arm,
                            in_fieldset: false,
                        });
                        path.owned = groups.len() == 1;
                    }
                }
            }
            for &index in &path.owners {
                owners[index].in_fieldset |= path.in_fieldset;
                owners[index].changing |= path.inherits;
            }
            if callers.is_empty() {
                continue;
            }
            let Some((root, _)) = plan.arm_path(arm).last() else {
                continue;
            };
            path.varying |= arm != Some(root);
            // Two paths to the same menu suffice for arrows. Bound repeated calls
            // and outlets without expanding all instances of a shared tree.
            let count = seen.entry((root, path.clone())).or_insert(0);
            if *count == 2 {
                continue;
            }
            *count += 1;
            let next = if let Some(call) = plan.fill_call(root) {
                // Cross the actual outlet, then leave the body through this use only.
                path.returns.push((call.parent, plan.caller_arm(call)));
                outlets.get(&call.def)
            } else if let Some((at, arm)) = path.returns.pop() {
                paths.push((at, arm, path));
                continue;
            } else {
                callers.get(&root)
            };
            for &(at, arm) in next.into_iter().flatten() {
                paths.push((at, arm, path.clone()));
            }
        }
        let changing = indexed || has(PropId::Disabled) || has(PropId::AccessibilityDisabled);
        for owner in owners.drain(..) {
            if owner.shared && !owner.in_fieldset {
                continue;
            }
            let parent = owner.site;
            let groups = &lists[&parent.0];
            let changing = changing || owner.changing;
            let tab = groups.contains("tablist") && roles.contains("tab");
            let radio = groups.contains("radiogroup") && roles.contains("radio");
            let menu = groups.contains("menu");
            fieldset |= owner.in_fieldset;
            if handles_keys && (tab || radio || menu) {
                authored.insert(parent.0);
            }
            if tab && changing
                || radio
                || groups.contains("toolbar") && indexed
                || menu && (changing || !seen_menus.insert(parent.0))
            {
                roving.insert(parent.0);
            } else if tab && controls_panel(id) {
                panels.insert(parent.0);
            }
        }
    }
    let mut keys = None;
    let mut menu = false;
    for (id, groups) in lists {
        // A menu without a control or link never holds the focus. A shared component can hold one.
        menu |= groups.contains("menu")
            && (held.contains(&id) || !plan.component_uses.is_empty())
            && props::binding(plan, id as usize, PropId::Popover).is_some()
            && !props::literal(plan, id as usize, PropId::Popover)
                .is_some_and(|kind| ["manual", "hint"].contains(&&*kind.to_ascii_lowercase()));
        if authored.contains(&id) {
            continue;
        }
        if roving.contains(&id) {
            keys = Some(Keys::Roving);
        } else if panels.contains(&id) && keys != Some(Keys::Roving) {
            keys = Some(Keys::Panels);
        } else if groups.contains("tablist") && keys.is_none() {
            keys = Some(if authored.is_empty() {
                Keys::Tabs
            } else {
                Keys::Guarded
            });
        }
    }
    let script = (keys.is_some() || menu || press).then_some(Script {
        keys,
        menu,
        fieldset,
        press,
    });
    Selection { script, authored }
}

pub(crate) fn emit(html: &mut Vec<u8>, root: Option<&str>, script: Script) {
    let keys = install(script, root.is_some());
    if root.is_none() {
        let end = "<script></script>".len() + crate::output::DOCUMENT_END.len();
        html.reserve_exact(keys.len() + end);
    }
    html.extend_from_slice(b"<script>");
    if let Some(root) = root {
        // A script inside a shadow tree has no currentScript.
        html.extend_from_slice(b"(()=>{const h=document.getElementById(");
        html.extend_from_slice(crate::resource::quote(root).as_bytes());
        html.extend_from_slice(b");const r=document.currentScript?h:h?.shadowRoot;if(!r||h.hasAttribute('data-exact-tabs'))return;h.setAttribute('data-exact-tabs','');");
    }
    html.extend_from_slice(keys.as_bytes());
    if root.is_some() {
        html.extend_from_slice(b"})();");
    }
    html.extend_from_slice(b"</script>");
}

// The web projects only focusable button and link members. Plain toolbars
// keep authored keys. An explicit index identifies their roving buttons.
fn rules() -> String {
    let mut rules = serde_json::json!({"toolbar": {"selector": "[tabindex]"}});
    for row in ROLE_KEYS {
        let mut selectors = row.member_tags.join(",");
        if selectors.is_empty() {
            selectors =
                crate::resource::comma(row.member_roles.iter().map(|r| format!("[role={r}]")));
        }
        let axis = match row.axis {
            RoleAxis::Both => "both",
            RoleAxis::Horizontal => "horizontal",
            RoleAxis::Vertical => "vertical",
        };
        rules[row.role] = serde_json::json!({
            "selector": selectors, "direct": !row.descendants, "axis": axis,
            "orient": row.orientation, "press": row.press,
        });
    }
    rules.to_string()
}

fn install(script: Script, fragment: bool) -> String {
    let root = if fragment { "r" } else { "document" };
    let mut out = String::new();
    if script.press {
        out.push_str(&crate::press_keys::install(root));
    }
    if script.menu {
        // The browser moves focus once the key's dispatch is over, when the event has no phase.
        // Alt+Tab switches windows, where the focus goes nowhere, but reaches buttons in Safari.
        // The lowest menu between the popover that lost focus and the one that gained it closes.
        out.push_str("(root=>{");
        out.extend(include_str!("menu-tab.js").lines().map(str::trim));
        out.push_str(&format!("}})({root});"));
    }
    let Some(selected) = script.keys else {
        return out;
    };
    let roving = matches!(selected, Keys::Panels | Keys::Roving);
    if roving {
        out.push_str(&format!("(()=>{{const root={root},rules={};", rules()));
        let recovery = crate::routes::select_template(
            include_str!("tab-recovery.js"),
            "panels",
            selected == Keys::Panels,
        );
        let recovery = crate::control_emission::disabled_guard(&recovery, script.fieldset);
        out.extend(recovery.lines().map(str::trim));
    }
    let mut keys = include_str!("tab-keys.js").to_owned();
    for (part, selected) in [
        ("fragment", fragment),
        ("guarded", selected != Keys::Tabs),
        ("roving", roving),
    ] {
        keys = crate::routes::select_template(&keys, part, selected);
    }
    out.extend(keys.lines().map(str::trim));
    out.push_if(roving, "})();");
    out
}

pub(crate) fn idempotent_inline_install(script: Script) -> String {
    format!(
        "if(!r._exactTabs){{r._exactTabs=1;{}}}",
        install(script, false)
    )
}

#[cfg(test)]
#[path = "tab_keys_tests.rs"]
mod tests;
