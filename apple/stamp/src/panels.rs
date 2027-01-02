//! Resolve panel IDs in the page that mounts each control.
use super::*;
use exact_core_plan::native_tables::{
    is_popover_hide_action, is_popover_show_action, is_popover_toggle_action, panel_id,
};
use exact_plan::ComponentUsesId;

#[derive(Clone)]
struct Mount {
    root: NodesId,
    fixed: bool,
    path: Vec<ComponentUsesId>,
}

impl Mount {
    fn word(&self, plan: &Plan, b: &BindingsRow) -> Option<String> {
        panel_id(plan, b.expr, &self.path)
            .map(|s| s.into_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| single_constant_word(plan, b))
    }
}

/// A fill reads the caller's props. Only a definition adds a frame to the ID expression.
/// An ordinary arm can hold a button but cannot prove that a named source is always there.
fn mounts(plan: &Plan, regions: &[bool], id: NodesId) -> Option<Vec<Mount>> {
    let (root, arms) = node_scope(plan, id)?;
    let mut todo = vec![(
        Mount {
            root,
            fixed: true,
            path: Vec::new(),
        },
        arms,
    )];
    let mut done = Vec::new();
    let mut budget = 1usize << 20;
    while let Some((mut mount, mut arms)) = todo.pop() {
        budget = budget.checked_sub(1 + mount.path.len())?;
        let Some(&arm) = arms
            .last()
            .filter(|a| regions[plan.arm(**a).region.0 as usize])
        else {
            mount.fixed &= arms.is_empty();
            done.push(mount);
            continue;
        };
        arms.pop();
        mount.fixed &= arms.is_empty();
        let mut outer = |call: ComponentUsesId, body: bool| {
            let u = plan.component_use(call);
            let (root, arms) = scope_from(plan, mount.root, u.parent, u.arm)?;
            let mut next = mount.clone();
            next.root = root;
            if body {
                next.path.push(call);
            }
            todo.push((next, arms));
            Some(())
        };
        match unique_arm_owner(plan, arm)? {
            ArmOwner::Slot(f) => {
                let def = plan.component_use(f.use_id).def;
                let slot = exactly_one(plan.component_slots.iter().filter(|s| s.def == def))?;
                let (_, path) = scope_from(plan, mount.root, slot.parent, slot.arm)?;
                if path != [plan.component_def(def).arm] {
                    return None;
                }
                outer(f.use_id, false)?;
            }
            ArmOwner::Def(def) => {
                for (i, u) in plan.component_uses.iter().enumerate() {
                    if u.def == def {
                        outer(ComponentUsesId(i as u32), true)?;
                    }
                }
            }
        }
    }
    (!done.is_empty()).then_some(done)
}

pub(super) fn panel_nodes(plan: &Plan) -> Option<BTreeSet<NodesId>> {
    use exact_core_plan::native_tables::{uikit_panel_mode, uikit_panel_role};
    use PropId::*;
    let commands = panel_commands(plan, false)?;
    let regions = plan.component_regions();
    let mut names = BTreeMap::new();
    let mut open_ids = Vec::new();
    let mut panels = BTreeMap::new();
    let mut missing = BTreeSet::new();
    let mut buttons = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let id = NodesId(index as u32);
        let prop = |key| last_prop(plan, &node, key);
        let mounts = || mounts(plan, &regions, id);
        if let Some(binding) = prop(Id) {
            let panel = prop(Popover)
                .is_some_and(|mode| all_closed_words(plan, &mode, uikit_panel_mode))
                && prop(AccessibilityRole)
                    .is_none_or(|role| all_closed_words(plan, &role, uikit_panel_role))
                && prop(Popovertarget).is_none();
            let placements = mounts().unwrap_or_else(|| {
                vec![Mount {
                    root: id,
                    fixed: false,
                    path: Vec::new(),
                }]
            });
            for m in placements {
                if let Some(name) = m.word(plan, &binding) {
                    let owner = m.fixed.then_some(m.root);
                    names
                        .entry(name.clone())
                        .or_insert_with(Vec::new)
                        .push((id, owner));
                    if panel {
                        if m.fixed {
                            panels.insert(name, (id, m.root));
                        } else {
                            missing.insert(id);
                        }
                    }
                } else {
                    if panel {
                        missing.insert(id);
                    }
                    if !closed_string_words(plan, &binding, |word| {
                        names.entry(word.to_owned()).or_default().push((id, None));
                    }) {
                        open_ids.push(open_id_pattern(plan, &binding));
                    }
                }
            }
        }
        // A custom button lowers to a pressable.
        let button = is_button(plan, &node) || node.node_type == NodeType::Pressable as u8;
        if prop(ContextPopover).is_some() || prop(Popover).is_some() || prop(Href).is_some() {
            continue;
        }
        let action = prop(Popovertargetaction);
        let mut add = |key, opens| {
            let target = prop(key)?;
            let targets = mounts()?
                .into_iter()
                .map(|m| Some((m.root, m.word(plan, &target)?)))
                .collect::<Option<Vec<_>>>()?;
            buttons.push((id, targets, opens));
            Some(())
        };
        if let Some(command) = prop(Command) {
            if button
                && prop(Popovertarget).is_none()
                && action.is_none()
                && all_closed_words(plan, &command, is_popover_command)
            {
                let opens =
                    all_closed_words(plan, &command, |s| !s.eq_ignore_ascii_case("hide-popover"));
                add(Commandfor, opens);
            }
        } else if button
            && prop(Commandfor).is_none()
            && action.is_none_or(|a| {
                all_closed_words(plan, &a, |v| {
                    is_popover_hide_action(v)
                        || is_popover_show_action(v)
                        || is_popover_toggle_action(v)
                })
            })
        {
            let opens =
                action.is_none_or(|a| all_closed_words(plan, &a, |v| !is_popover_hide_action(v)));
            add(Popovertarget, opens);
        }
    }
    let mut opened = BTreeSet::new();
    let open_shadows = |name: &str| open_ids.iter().any(|pat| pattern_may_match(pat, name));
    let unique_panel = |name: &str| {
        panels
            .get(name)
            .filter(|_| names[name].len() == 1 && !open_shadows(name))
    };
    for command in commands {
        let &(panel, owner) = unique_panel(&command.target)?;
        if let Some(source) = command.source.as_deref() {
            let sites = names.get(source)?;
            let &(id, root) = sites.first()?;
            if command.range && !plain_editor(plan, &plan.node(id))
                || sites.len() != 1
                || open_shadows(source)
                || panel == id
                || root != Some(owner)
            {
                return None;
            }
        }
        if command.opens {
            opened.insert(command.target.into_owned());
        }
    }
    let mut controls = Vec::new();
    for (id, targets, opens) in buttons {
        let resolved = targets
            .iter()
            .map(|(root, target)| {
                let &(panel, owner) = unique_panel(target)?;
                (*root == owner).then_some(panel)
            })
            .collect::<Option<Vec<_>>>();
        if let Some(declarations) = resolved {
            if opens {
                opened.extend(targets.into_iter().map(|(_, name)| name));
            }
            controls.push((id, declarations));
        }
    }
    // A shared declaration is admitted only if every mounted panel has an opener.
    let mut accepted = BTreeSet::new();
    for (name, (panel, _)) in panels {
        if opened.contains(&name) {
            accepted.insert(panel);
        } else {
            missing.insert(panel);
        }
    }
    accepted.retain(|id| !missing.contains(id));
    for (button, declarations) in controls {
        if declarations.iter().all(|panel| accepted.contains(panel)) {
            accepted.insert(button);
        }
    }
    Some(accepted)
}
