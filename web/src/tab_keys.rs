//! Build-time selection of the optional browser role keys (LLP 1172.011 E6).
use crate::control::Inert;
use crate::events::Template;
use crate::{expr, plan::Plan, projection::props};
use exact_kernel_style::{NodeType, PropId, RoleAxis, ROLE_KEYS};
use exact_plan::{ArmsId, EventKind, NodesId, NodesRow};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) struct Selection {
    // A request writes the markers. Its listener is already in the published script.
    #[serde(skip)]
    pub(crate) script: Option<Script>,
    pub(crate) authored: BTreeSet<u32>,
    /// The groups marked with data-exact-arrows.
    supplied: BTreeSet<u32>,
    guarded_openers: BTreeSet<u32>,
    /// The elements whose keys keep Up and Down for the grid or vertical toolbar around them.
    group_keys: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Keys {
    Tabs,
    Guarded,
    /// Only panel links require roving focus. Other fixed lists keep native Tab order.
    Panels,
    Roving,
    Menus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Script {
    pub(crate) keys: Option<Keys>,
    /// Include nested groups even when they handle their own keys.
    pub(crate) groups: [bool; ROLE_KEYS.len()],
    pub(crate) press: bool,
    pub(crate) segments: bool,
    /// Close an automatic menu popover when Tab leaves it.
    pub(crate) menu: bool,
    pub(crate) fieldset: bool,
    pub(crate) inert: Inert,
    /// A dialog can stand inside a group and keep its own keys.
    pub(crate) dialogs: bool,
    /// A modal dialog can return focus to a toolbar or grid.
    pub(crate) returns: bool,
    /// A tab can replace another in its list. The one that names the same panel keeps the stop.
    pub(crate) replace: bool,
    /// A menu takes Home, End, Page Up and Page Down.
    pub(crate) menu_ends: bool,
    /// At least one group uses data-exact-arrows.
    pub(crate) widgets: bool,
    pub(crate) grid: bool,
    pub(crate) listbox: bool,
    /// The options of a virtualized listbox can all be outside its window.
    pub(crate) rows: bool,
    pub(crate) tree: bool,
    /// Only the page can tell whether a field controls a listbox or a tree.
    pub(crate) popups: bool,
    /// A grid with authored keys separates its controls from toolbar and menu keys.
    pub(crate) own_grid: bool,
    /// A group or menu button hears arrows before an enclosing action can stop them.
    pub(crate) own_groups: bool,
    /// A shared menu button leaves the arrows to a group with keys and opens its menu elsewhere.
    pub(crate) group_keys: bool,
}

impl Selection {
    // A split route can share its listener with a sibling that needs arrow keys.
    pub(crate) fn for_script(&self, script: Option<Script>) -> Self {
        if script.and_then(|s| s.keys).is_none() {
            return Self {
                script: self.script,
                ..Self::default()
            };
        }
        self.clone()
    }

    pub(crate) fn menus(&self) -> bool {
        self.script.and_then(|s| s.keys) == Some(Keys::Menus)
    }

    // An arrow's held click opens its menu on that arrow's item. Later arrows find the menu
    // open and only tell which end takes the focus.
    pub(crate) fn replay_arrow(&self) -> &'static str {
        crate::control_emission::pick(self.menus(), "if(e._exactArrow)e._exactArrow();else ")
    }

    pub(crate) fn supplies(&self, site: u32) -> bool {
        self.supplied.contains(&site)
    }

    pub(crate) fn marker(&self, site: u32) -> Option<&'static str> {
        if self.authored.contains(&site) {
            Some("data-exact-key")
        } else if self.guarded_openers.contains(&site) {
            Some("data-exact-keyup")
        } else if self.group_keys.contains(&site) {
            Some("data-exact-group-keys")
        } else if self.supplies(site) {
            Some("data-exact-arrows")
        } else {
            None
        }
    }
}

pub(crate) fn select(plan: &Plan) -> Selection {
    let all = select_arms(plan, plan.facts.route_arms.clone().unwrap_or_default());
    all.for_script(all.script)
}

// Match the browser's invoker precedence. A bound target can change on a later turn.
fn opens_menu(plan: &Plan, site: usize, menus: &BTreeSet<u32>) -> bool {
    let targets = |prop| {
        props::has_prop(plan, site, prop)
            && props::direct(plan, site, prop)
                .and_then(|name| props::idref::target_site(plan, Some(site), name).ok())
                .is_none_or(|id| menus.contains(&(id as u32)))
    };
    if props::has_prop(plan, site, PropId::Commandfor) {
        let shows = props::binding(plan, site, PropId::Command).is_some_and(|binding| {
            crate::plan::literal_string(plan, binding.expr).is_none_or(|c| {
                c.eq_ignore_ascii_case("show-popover") || c.eq_ignore_ascii_case("toggle-popover")
            })
        });
        if shows && targets(PropId::Commandfor) {
            return true;
        }
        // A mounted command target can disappear while the popover target stays.
        if !plan.facts.mounted_refs {
            return false;
        }
    }
    !props::direct(plan, site, PropId::Popovertargetaction)
        .is_some_and(|a| a.eq_ignore_ascii_case("hide"))
        && targets(PropId::Popovertarget)
}

fn values(plan: &Plan, site: usize, prop: PropId) -> BTreeSet<String> {
    possible(plan, site, prop).0
}

fn possible(plan: &Plan, site: usize, prop: PropId) -> (BTreeSet<String>, bool) {
    let mut names = BTreeSet::new();
    if let Some(binding) = props::binding(plan, site, prop) {
        if let Some(name) = crate::plan::literal_string(plan, binding.expr) {
            return (BTreeSet::from([name.to_owned()]), true);
        }
        let mut scope = expr::Scope::at_arm(plan, plan.node(exact_plan::NodesId(site as u32)).arm);
        scope.finite_items = true;
        // Keyboard rules cover every possible role, even when the initial slot is fixed.
        scope.optional_style = prop == PropId::AccessibilityRole;
        scope.validate_only = prop != PropId::AccessibilityRole;
        let found = expr::finite(plan, binding.expr, &scope, &mut |value| {
            if let Some(name) = value.as_str() {
                names.insert(name.to_owned());
            }
            Ok(String::new())
        });
        if prop == PropId::Popover && found.is_err() {
            // An open-ended binding can name an automatic popover.
            names.insert("auto".into());
        }
        return (names, found.is_ok());
    }
    (names, true)
}

#[derive(Clone, Default, Eq, Ord, PartialEq, PartialOrd)]
struct MemberPath {
    returns: Vec<(Option<NodesId>, Option<ArmsId>)>,
    owners: Vec<usize>,
    owned: bool,
    varying: bool,
    in_fieldset: bool,
    inherits: bool,
    wrapped: bool,
    guarded: bool,
    /// The nearest element around the button that hears keys.
    heard: Option<u32>,
    /// A dialog or popover stands between the button and what is left of the path.
    apart: bool,
    enclosing_groups: Vec<u32>,
}

struct Owner {
    site: NodesId,
    changing: bool,
    replaceable: bool,
    in_fieldset: bool,
    in_header: bool,
}

struct Member {
    site: usize,
    roles: BTreeSet<String>,
    handles_keys: bool,
    focusable: bool,
    button: bool,
    /// The element can take an arrow key in its group.
    stop: bool,
}

fn choices(roles: &BTreeSet<String>) -> bool {
    roles.contains("listbox") || roles.contains("tree")
}

fn grid_cell(plan: &Plan, site: usize, roles: &BTreeSet<String>) -> bool {
    let row = ROLE_KEYS.iter().find(|row| row.role == "grid");
    row.is_some_and(|row| row.member_roles.iter().any(|role| roles.contains(*role)))
        || matches!(
            props::direct(plan, site, PropId::SemanticTag),
            Some("td" | "th")
        )
}

/// Whether a dialog or popover separates what it holds from the group around it.
fn stands_apart(plan: &Plan, site: NodesId) -> bool {
    props::has_prop(plan, site.0 as usize, PropId::Popover)
        || crate::projection::nodes::plan_element(plan, &plan.node(site))
            .is_ok_and(|(tag, _)| tag == "dialog")
}

/// Whether a control uses the arrows itself or takes no focus, as a select, a slider or a
/// progress bar does. A toolbar passes these over, as `widgets` in `tab-recovery.js` does.
fn own_arrows(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    node.node_type == NodeType::Control as u8
        && props::direct(plan, site, PropId::Type)
            .is_some_and(|kind| !matches!(kind, "button" | "checkbox"))
}

pub(crate) fn select_arms(plan: &Plan, mut arms: BTreeMap<u32, usize>) -> Selection {
    if !crate::plan::has_prop(plan.bindings.iter(), PropId::AccessibilityRole)
        && !crate::plan::has_prop(plan.bindings.iter(), PropId::AccessibilityElementsHidden)
    {
        return Selection::default();
    }
    let mut lists = BTreeMap::new();
    let mut all_roles_known = true;
    let mut panel_sites = BTreeSet::new();
    let mut mounted_ids = BTreeSet::new();
    let mut members = Vec::new();
    let mut automatic = BTreeSet::new();
    let mut keyup_sites = BTreeSet::new();
    let mut keydown_sites = BTreeSet::new();
    let mut key_sites = BTreeSet::new();
    // A fixed grid or vertical toolbar reserves Up and Down for the app's own keys.
    let mut vertical_sites = BTreeSet::new();
    let mut authored = BTreeSet::new();
    // The groups that keep their own arrow keys.
    let mut keyed = BTreeSet::new();
    let mut supplied = BTreeSet::new();
    let mut invokers = BTreeSet::new();
    let mut segments = false;
    let mut seen_toolbars = BTreeSet::new();
    for &(id, arm) in expr::constant_guards(plan) {
        arms.entry(id).or_insert(arm);
    }
    let mut guarded = plan.unselected();
    guarded.facts.route_arms = (!arms.is_empty()).then_some(arms).into();
    let press = crate::press_keys::selected(&guarded);
    for (id, node) in plan.nodes.iter().enumerate() {
        let button = node.node_type == NodeType::Control as u8
            || node.node_type == NodeType::Pressable as u8;
        let focusable = crate::active::focusable(plan, id, &node);
        if !crate::regions::included(&guarded, node.parent, node.arm) {
            continue;
        }
        let (roles, known) = possible(&guarded, id, PropId::AccessibilityRole);
        all_roles_known &= known;
        if roles.contains("tabpanel") {
            panel_sites.insert(id);
            // A mounted reference may name a panel in a different conditional arm.
            if plan.facts.mounted_refs {
                mounted_ids.extend(values(&guarded, id, PropId::Id));
            }
        }
        let mut handles_keys = false;
        let mut keyup = false;
        for handler in node.handlers.iter() {
            let event = plan.handler(handler).event;
            if event == EventKind::Key {
                keydown_sites.insert(id as u32);
            }
            if let Ok(row) = crate::active::events::admit(event) {
                handles_keys |= matches!(row.dom, "keydown" | "keyup" | "keypress");
                keyup |= row.dom == "keyup";
            }
        }
        if handles_keys {
            key_sites.insert(id as u32);
        }
        if keyup && (button || roles.contains("toolbar")) {
            keyup_sites.insert(id as u32);
        }
        if roles.len() == 1
            && (roles.contains("grid")
                || roles.contains("toolbar")
                    && props::direct(plan, id, PropId::AccessibilityOrientation)
                        == Some("vertical"))
        {
            vertical_sites.insert(id as u32);
        }
        if roles.contains("menu")
            && values(&guarded, id, PropId::Popover)
                .iter()
                .any(|kind| kind.is_empty() || kind.eq_ignore_ascii_case("auto"))
        {
            automatic.insert(id as u32);
        }
        if choices(&roles) || ROLE_KEYS.iter().any(|k| roles.contains(k.role)) {
            if handles_keys {
                let own = if choices(&roles) || roles.contains("toolbar") || roles.contains("grid")
                {
                    &mut keyed
                } else {
                    &mut authored
                };
                own.insert(id as u32);
            }
            lists.insert(id as u32, roles);
        } else {
            let stop = button && !own_arrows(plan, id, &node)
                || crate::press_keys::widget(plan, &node)
                || grid_cell(plan, id, &roles)
                || roles.contains("option")
                || roles.contains("treeitem");
            if focusable || stop || handles_keys {
                members.push(Member {
                    site: id,
                    roles,
                    handles_keys,
                    focusable,
                    button,
                    stop,
                });
            }
        }
    }
    // A field keeps focus while it drives its popup. A virtual tree can omit ancestors.
    let mut popups = false;
    if lists.values().any(choices) {
        let mut controlled = BTreeMap::<String, Vec<Option<ArmsId>>>::new();
        let mut computed = false;
        for (site, node) in plan.view_nodes() {
            let (names, known) = possible(&guarded, site, PropId::AccessibilityControls);
            computed |= !known;
            for name in names.iter().flat_map(|list| list.split_ascii_whitespace()) {
                controlled.entry(name.into()).or_default().push(node.arm);
            }
        }
        let virtualized = |site| {
            props::binding(plan, site, PropId::Virtualized)
                .and_then(|b| expr::constant(plan, b.expr, &expr::Scope::default()))
                .is_some_and(|value| value.as_bool() == Some(true))
        };
        for (&id, roles) in &lists {
            if !choices(roles) {
                continue;
            }
            let site = id as usize;
            let (ids, known) = possible(&guarded, site, PropId::Id);
            let fields: Vec<_> = (ids.iter().filter_map(|id| controlled.get(id)))
                .flatten()
                .collect();
            // A field in an arm around the group is on the page whenever the group is. The page looks
            // for any other, such as one of another route.
            let mut around = plan.arm_path(plan.node(NodesId(id)).arm);
            let beside = fields.iter().any(|arm| arm.is_none())
                || around.any(|(arm, _)| fields.contains(&&Some(arm)));
            if roles.contains("tree") && virtualized(site)
                || props::has_prop(plan, site, PropId::AccessibilityActiveDescendant)
                || beside
            {
                keyed.insert(id);
            } else {
                popups |= !fields.is_empty()
                    || if known {
                        computed && !ids.is_empty()
                    } else {
                        computed || !controlled.is_empty()
                    };
            }
        }
    }
    if !(lists.values()).any(|r| choices(r) || r.contains("toolbar") || r.contains("grid")) {
        members.retain(|member| member.focusable);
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
    // Follow shared bodies through each use so the caller owns its members' keys.
    if !lists.is_empty() {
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
    let mut replacing = BTreeSet::new();
    let mut held = BTreeSet::new();
    let mut guarded_openers = BTreeSet::new();
    let mut group_keys = BTreeSet::new();
    let mut wrapped = BTreeSet::new();
    let check_openers = !automatic.is_empty() && !key_sites.is_empty();
    let mut wrapped_openers = BTreeSet::new();
    let mut fieldset = false;
    // A single fixed menu item has no arrow destination.
    let mut seen_menus = BTreeSet::new();
    let mut paths = Vec::new();
    let mut owners: Vec<Owner> = Vec::new();
    for member in members {
        let Member {
            site: id,
            roles,
            handles_keys,
            button,
            ..
        } = member;
        let has = |prop| props::binding(plan, id, prop).is_some();
        let indexed = has(PropId::TabIndex);
        let node = plan.node(NodesId(id as u32));
        let opener = check_openers && opens_menu(plan, id, &automatic);
        let guarded = opener && keyup_sites.contains(&(id as u32));
        if guarded {
            guarded_openers.insert(id as u32);
        }
        // What hears the keys in a group that holds the button, and whether another use of the
        // button has no such group.
        let (mut hearing, mut free) = (Vec::new(), false);
        let mut seen = BTreeMap::new();
        paths.push((
            node.parent,
            node.arm,
            MemberPath {
                guarded,
                // A field keeps its own keys.
                owned: !(button
                    || member.stop
                    || handles_keys && node.node_type != NodeType::TextInput as u8),
                ..Default::default()
            },
        ));
        while let Some((at, arm, mut path)) = paths.pop() {
            let parent = crate::mode::dom_parent(plan, at, arm);
            let mut child = None;
            for parent in crate::mode::ancestry(plan, parent) {
                if roles.contains("tab")
                    && !path.owners.is_empty()
                    && props::direct(plan, parent.0 as usize, PropId::SemanticTag) == Some("header")
                {
                    for &index in &path.owners {
                        owners[index].in_header = true;
                    }
                }
                if fieldsets.contains(&parent.0) {
                    path.in_fieldset = true;
                    path.inherits |=
                        !has(PropId::Href) && child.is_none_or(|id| !legends.contains(&id));
                }
                child = Some(parent);
                if opener {
                    // Keys between the button and its group belong to the group too.
                    if key_sites.contains(&parent.0) {
                        path.heard.get_or_insert(parent.0);
                    }
                    let reserves = path.owners.is_empty() && vertical_sites.contains(&parent.0);
                    if keyup_sites.contains(&parent.0)
                        || reserves && keydown_sites.contains(&parent.0)
                    {
                        path.guarded = true;
                        // A shared button can also appear outside this group.
                        guarded_openers.insert(if arm == node.arm { id as u32 } else { parent.0 });
                    } else if let Some(heard) = path.heard.filter(|_| reserves && !path.apart) {
                        path.guarded = true;
                        hearing.push(heard);
                    }
                    path.apart |= stands_apart(plan, parent);
                }
                if keydown_sites.contains(&parent.0) {
                    path.wrapped = opener;
                    wrapped.extend(path.owners.iter().map(|&index| owners[index].site.0));
                }
                // Only the nearest group owns the keys. Every surrounding menu holds focus.
                if let Some(groups) = lists.get(&parent.0) {
                    if member.focusable {
                        held.insert(parent.0);
                    }
                    if opener {
                        path.enclosing_groups.push(parent.0);
                    }
                    if !path.owned {
                        let replaceable = path.varying || arm != plan.node(parent).arm;
                        path.owners.push(owners.len());
                        owners.push(Owner {
                            site: parent,
                            changing: replaceable,
                            replaceable,
                            in_fieldset: false,
                            in_header: false,
                        });
                        path.owned = groups.len() == 1;
                    }
                }
            }
            for &index in &path.owners {
                owners[index].in_fieldset |= path.in_fieldset;
                owners[index].changing |= path.inherits;
            }
            let root = if callers.is_empty() {
                None
            } else {
                plan.arm_path(arm).last()
            };
            let Some((root, _)) = root else {
                free |= !path.guarded;
                if path.wrapped && !path.guarded {
                    wrapped_openers.insert((id, path.enclosing_groups));
                }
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
            let Some(next) = next else {
                free |= !path.guarded;
                if path.wrapped && !path.guarded {
                    wrapped_openers.insert((id, path.enclosing_groups));
                }
                continue;
            };
            for &(at, arm) in next {
                paths.push((at, arm, path.clone()));
            }
        }
        // A button that keeps the arrows in every use needs no test of its place.
        if free {
            group_keys.extend(hearing);
        } else if !hearing.is_empty() {
            guarded_openers.insert(id as u32);
        }
        let changing = indexed || has(PropId::Disabled) || has(PropId::AccessibilityDisabled);
        for owner in owners.drain(..) {
            let parent = owner.site;
            let groups = &lists[&parent.0];
            let changing = changing || owner.changing;
            let (toolbar, grid) = (groups.contains("toolbar"), groups.contains("grid"));
            if (toolbar || grid) && props::idref::opens_modal(plan, id) {
                invokers.insert(parent.0);
            }
            if handles_keys && (toolbar || grid || choices(groups)) {
                keyed.insert(parent.0);
            } else if member.stop
                && (groups.contains("listbox") && roles.contains("option")
                    || groups.contains("tree") && roles.contains("treeitem")
                    || grid
                    || toolbar && (owner.replaceable || !seen_toolbars.insert(parent.0)))
            {
                supplied.insert(parent.0);
            }
            fieldset |= owner.in_fieldset && (button || toolbar || grid || choices(groups));
            // The browser moves focus between the buttons and links of other groups.
            if !button {
                continue;
            }
            let tab = groups.contains("tablist") && roles.contains("tab");
            let radio = groups.contains("radiogroup") && roles.contains("radio");
            segments |= (radio || tab && owner.in_header)
                && plan.events(&node).any(|event| event == EventKind::Press);
            let menu = groups.contains("menu");
            if handles_keys && (tab || radio || menu) {
                authored.insert(parent.0);
            }
            if tab && owner.replaceable && has(PropId::AccessibilityControls) {
                replacing.insert(parent.0);
            }
            let several = menu && !seen_menus.insert(parent.0);
            if (tab || menu) && changing || radio || toolbar && indexed || several {
                roving.insert(parent.0);
            } else if tab && controls_panel(id) {
                panels.insert(parent.0);
            }
        }
    }
    let supplied = &supplied - &keyed;
    let widgets = !supplied.is_empty();
    let supplies = |role: &str| supplied.iter().any(|id| lists[id].contains(role));
    let grid = supplies("grid");
    let listbox = supplies("listbox");
    let tree = supplies("tree");
    let keyed_grid = !grid && keyed.iter().any(|id| lists[id].contains("grid"));
    let mut own_groups = false;
    let dialogs =
        crate::control::holds_dialog(&guarded, false, |id| lists.contains_key(&(id as u32)));
    let returns = (grid || supplies("toolbar"))
        && (!invokers.is_disjoint(&supplied)
            || contract::binds_dialog(plan)
            || crate::commands::reaches_command(plan, "showModal"))
        && (dialogs || crate::control::holds_dialog(&guarded, true, |_| false));
    let (mut keys, mut menu_ends) = (None, false);
    let menu = !automatic.is_disjoint(&held);
    // The editor also creates a menu for its block handles.
    let groups = std::array::from_fn(|i| {
        let role = ROLE_KEYS[i].role;
        !all_roles_known
            || role == "menu" && !plan.facts.replies.handle_sites.is_empty()
            || lists.values().any(|roles| roles.contains(role))
    });
    for (id, groups) in lists {
        if authored.contains(&id) {
            continue;
        }
        let moves = roving.contains(&id) || supplied.contains(&id);
        own_groups |=
            wrapped.contains(&id) && !keyed.contains(&id) && (moves || groups.contains("tablist"));
        if moves {
            keys = Some(Keys::Roving);
            menu_ends |= groups.contains("menu");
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
    // A later member can take over the keys of the menu or any enclosing group.
    automatic.retain(|id| seen_menus.contains(id) && !authored.contains(id));
    if !automatic.is_empty() {
        keys = Some(Keys::Menus);
        own_groups |= wrapped_openers.into_iter().any(|(id, groups)| {
            groups.iter().all(|g| !authored.contains(g)) && opens_menu(plan, id, &automatic)
        });
    } else {
        guarded_openers.clear();
    }
    // With `own_groups`, a grid or vertical toolbar keeps the arrows without a mark.
    if automatic.is_empty() || own_groups {
        group_keys.clear();
    }
    let script = (keys.is_some() || menu || press || segments).then_some(Script {
        segments,
        keys,
        groups,
        menu,
        fieldset,
        inert: Inert::for_plan(plan),
        dialogs,
        returns,
        replace: !replacing.is_subset(&authored),
        menu_ends,
        widgets,
        grid,
        listbox,
        rows: supplied
            .iter()
            .any(|&id| crate::list_window::reaches_options(plan, NodesId(id))),
        tree,
        popups: popups && (listbox || tree),
        own_grid: keyed_grid
            && (widgets || !group_keys.is_empty() || own_groups && keys == Some(Keys::Menus)),
        own_groups,
        group_keys: !group_keys.is_empty(),
        press,
    });
    Selection {
        script,
        authored,
        supplied,
        guarded_openers,
        group_keys,
    }
}

pub(crate) fn emit(
    html: &mut Vec<u8>,
    root: Option<&str>,
    script: Script,
    import_map: Option<&mut std::ops::Range<usize>>,
) {
    use crate::control_emission::{optional, pick};

    let inline = |js: String, separate_menu| {
        let mut out = String::with_capacity(js.len() + "<script></script>".len());
        out.push_str("<script>");
        if let Some(id) = root {
            // A script inside a shadow tree has no currentScript.
            let host = crate::resource::quote(id);
            out.push_str(&format!("(()=>{{const h=document.getElementById({host});const r=document.currentScript?h:h?.shadowRoot;"));
            out.push_str(if separate_menu {
                "if(!r||r._exactMenu)return;r._exactMenu=1;"
            } else {
                "if(!r||h.hasAttribute('data-exact-tabs'))return;h.setAttribute('data-exact-tabs','');"
            });
        }
        out.push_str(&js);
        out.push_if(root.is_some(), "})();");
        out.push_str("</script>");
        out
    };
    let keys = install(
        Script {
            menu: false,
            ..script
        },
        root.is_some(),
    );
    let early = optional(script.menu, || {
        let target = if root.is_some() { "r" } else { "document" };
        inline(menu_listener(target), !keys.is_empty())
    });
    // A page that imports its modules adopts its boxes by their places after this script has run,
    // so it may not find the script there.
    let leave = pick(
        root.is_none() && import_map.is_some(),
        "document.currentScript.remove();",
    );
    let keys = optional(!keys.is_empty(), || inline(keys + leave, false));
    html.reserve_exact(early.len() + keys.len() + crate::output::DOCUMENT_END.len());
    // Capture the invoker before the first menu can open. A command can open
    // a submenu without leaving an invoker attribute.
    if script.menu {
        const END: &[u8] = b"</head>";
        let at = if root.is_some() {
            0
        } else {
            html.windows(END.len())
                .position(|w| w == END)
                .expect("a published document has a head")
        };
        html.splice(at..at, early.bytes());
        // Transaction maps precede this script in the head. Region maps follow it in the body.
        if let Some(range) = import_map.filter(|range| range.start >= at) {
            range.start += early.len();
            range.end += early.len();
        }
    }
    html.extend_from_slice(keys.as_bytes());
}

// A toolbar with authored keys identifies its roving buttons with an explicit index.
fn rules(script: Script) -> String {
    let panels = script.keys == Some(Keys::Panels);
    let mut rules = serde_json::json!({});
    if script.listbox {
        rules["listbox"] = serde_json::json!({"selector":"[role=option]", "entry":"aria-selected"});
    }
    if script.tree {
        rules["tree"] = serde_json::json!({"selector":"[role=treeitem]", "entry":"aria-selected"});
    }
    if script.own_grid {
        rules["grid"] = serde_json::json!({});
    }
    for (row, used) in ROLE_KEYS.iter().zip(script.groups) {
        if !used || row.role == "grid" && !script.grid {
            continue;
        }
        let toolbar = row.role == "toolbar";
        if toolbar && !script.widgets {
            rules[row.role] = serde_json::json!({"selector": "[tabindex]"});
            continue;
        }
        let mut selectors = row.member_tags.join(",");
        if toolbar {
            selectors = "[tabindex]".into();
        } else if row.role == "grid" {
            let roles = row.member_roles.iter().map(|r| format!("[role={r}]"));
            selectors = crate::resource::comma(roles.chain(["td".into(), "th".into()]));
        } else if selectors.is_empty() {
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
        if let Some(props::Disposition::Attribute(name, ..)) = row.tab_entry.map(props::disposition)
        {
            rules[row.role]["entry"] = name.into();
        }
    }
    // Other groups still bound a panel list's membership, but need no key rules of their own.
    for (role, row) in rules.as_object_mut().unwrap() {
        row.as_object_mut()
            .unwrap()
            .retain(|_, value| (!panels || role == "tablist") && value.as_bool() != Some(false));
    }
    rules.to_string()
}

fn menu_listener(root: &str) -> String {
    // The browser moves focus once the key's dispatch is over, when the event has no phase.
    // Alt+Tab switches windows, where the focus goes nowhere, but reaches buttons in Safari.
    // Close the outermost menu that the destination does not share.
    let mut out = String::from("(root=>{");
    out.extend(include_str!("menu-tab.js").lines().map(str::trim));
    out.push_str(&format!("}})({root});"));
    out
}

fn install(script: Script, fragment: bool) -> String {
    let root = if fragment { "r" } else { "document" };
    let mut out = String::new();
    // After a drag the browser clicks the common parent, or the starting button
    // under pointer capture. Wait for that click so a scroll or cancellation wins.
    if script.segments {
        out.extend(include_str!("segment-drag.js").lines().map(str::trim));
        out.push_str(&format!("({root});"));
    }
    if script.press {
        out.push_str(&crate::press_keys::install(root));
    }
    if script.menu {
        out.push_str(&menu_listener(root));
    }
    let Some(selected) = script.keys else {
        return out;
    };
    let menus = selected == Keys::Menus;
    let roving = matches!(selected, Keys::Panels | Keys::Roving | Keys::Menus);
    if roving {
        let toolbar = selected != Keys::Panels
            && ROLE_KEYS
                .iter()
                .zip(script.groups)
                .any(|(row, used)| used && row.role == "toolbar");
        out.push_str(&format!(
            "(()=>{{const root={root},rules={};",
            rules(script)
        ));
        // `left` is the element whose next focusin leaves a menu waiting: a focus action can open the
        // menu before its own focusin, and a window can return focus to the same button.
        // Reset the arrow at beforetoggle because a close and reopen can share one toggle event.
        // An opening that the app cancels puts back what it replaced.
        // Firefox leaves a focused option that is partly in view where it is, so `navigate` also
        // scrolls to it. Enter and Space press an item, so they end the label that a person types.
        // A virtualized list with no usable mounted option is a Tab stop itself, and gives a focus
        // from the keyboard to its first usable option. A click leaves the list where it is. The
        // search mounts rows, which calls `update`, so only a new focus starts it.
        let mut recovery = include_str!("tab-recovery.js").to_owned();
        for (part, selected) in [
            ("panels", selected == Keys::Panels),
            ("local", script.own_groups),
            ("tree", script.tree),
            // Inside the next one.
            ("claim", fragment || script.own_groups),
            ("rows", script.rows),
            ("choices", script.tree || script.listbox),
            ("returns", script.returns),
            ("popups", script.popups),
            ("widgets", script.widgets),
            ("toolbar", toolbar),
            ("grid", script.grid),
            ("bound", script.own_grid),
            ("fragment", fragment),
        ] {
            recovery = crate::routes::select_template(&recovery, part, selected);
        }
        // A cell is a stop when it can be pressed or holds no control. Up and Down take the last
        // cell that starts at or before the column, because a wide cell stands in each column
        // that it spans. The record of a grid stays until its elements or attributes change, so an
        // arrow or a new text in a large grid does not read every cell.
        let recovery = recovery.replace("/*grid-keys*/", include_str!("grid-keys.js"));
        let recovery = crate::routes::select_template(&recovery, "menus", menus);
        let recovery = crate::routes::select_template(&recovery, "replace", script.replace);
        let recovery = crate::routes::select_template(&recovery, "dialogs", script.dialogs);
        let recovery = crate::control_emission::disabled_guard(&recovery, script.fieldset);
        let recovery = script.inert.guard(&recovery);
        out.extend(recovery.lines().map(str::trim));
    } else if script.own_groups {
        out.push_str(&format!(
            "(()=>{{const root={root},group=n=>{};",
            crate::control_emission::choose(
                script.dialogs,
                "[n.closest?.('[role=tablist],dialog:modal')].find(p=>p?.role==='tablist')",
                "n.closest?.('[role=tablist]')",
            )
        ));
    }
    // Capture can stop before the button. Remove the previous listener so a button
    // action that loaded between presses gets the first chance to cancel.
    let mut keys = include_str!("tab-keys.js").to_owned();
    for (part, selected) in [
        // These parts hold others in their second half.
        ("pages", script.menu_ends),
        ("fragment", fragment),
        ("choices", script.tree || script.listbox),
        ("widgets", script.widgets),
        ("grid", script.grid),
        ("claim", fragment || script.own_groups),
        // This part is also inside the next one, so it is selected first.
        ("ends", script.menu_ends || script.widgets),
        ("wrapped", script.own_groups),
        ("group-keys", script.group_keys),
        ("menus", menus),
        ("local", script.own_groups),
        ("guarded", selected != Keys::Tabs),
        // Inside the next one.
        ("dialogs", script.dialogs),
        ("roving", roving),
    ] {
        keys = crate::routes::select_template(&keys, part, selected);
    }
    out.extend(keys.lines().map(str::trim));
    out.push_if(roving || script.own_groups, "})();");
    out
}

pub(crate) fn idempotent_inline_install(script: Script) -> String {
    format!(
        "if(!r._exactTabs){{r._exactTabs=1;{}}}",
        install(script, false)
    )
}

const REL_ERROR: &str = r#"On a tab button, omit `rel`, leave it empty or use "search" with optional "action" in any order. Repeated words count once."#;

pub(crate) fn live_relation(
    plan: &Plan,
    code: exact_plan::Code,
    scope: &expr::Scope,
    value: &str,
) -> Result<String, String> {
    if let Ok(rel) = serde_json::from_str::<String>(value) {
        return relation(Some(&rel));
    }
    expr::finite(plan, code, scope, &mut |v| relation(v.as_str())).map_err(|_| REL_ERROR)?;
    Ok(String::new())
}

/// HTML buttons have no link types. Only a button with role="tab" can carry `rel` in Contract.
pub(crate) fn relation(rel: Option<&str>) -> Result<String, String> {
    let rel = rel.ok_or(REL_ERROR)?;
    let mut search = false;
    for word in rel.split_ascii_whitespace() {
        if word.eq_ignore_ascii_case("search") {
            search = true;
        } else if !word.eq_ignore_ascii_case("action") {
            return Err(REL_ERROR.into());
        }
    }
    if search || rel.trim_ascii().is_empty() {
        Ok(String::new())
    } else {
        Err(REL_ERROR.into())
    }
}

#[cfg(test)]
#[path = "tab_keys_tests.rs"]
mod tests;
