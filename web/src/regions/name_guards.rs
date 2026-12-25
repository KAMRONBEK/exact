//! Route-name guards: the arms each route's selection emits.
use super::*;

#[derive(Default)]
pub(crate) struct NameGuards {
    pub(super) by_name: BTreeMap<String, Vec<u32>>,
    pub(super) other: Vec<u32>,
    pub(super) short_circuit: BTreeSet<u32>,
    /// At sites with indexed guards, the children every route must consider.
    kept: BTreeMap<Site, Vec<usize>>,
    /// Guards with an empty false arm are needed only on the named route.
    quiet: BTreeMap<(String, Site), Vec<usize>>,
    pub(super) names: BTreeMap<u32, String>,
    /// The guards that only one route name passes, with that name. They may read the current
    /// one through a derive.
    one_page: BTreeMap<u32, String>,
}

type Site = (Option<exact_plan::NodesId>, Option<ArmsId>);

/// The selected regions in plan order, or None to walk the site's ordinary children.
pub(crate) fn route_candidates(
    plan: &Plan,
    parent: Option<exact_plan::NodesId>,
    arm: Option<exact_plan::ArmsId>,
) -> Option<Vec<usize>> {
    let arms = plan.facts.route_arms.as_ref()?;
    if !arms.contains_key(&SPARSE_NAME_GUARDS) {
        return None;
    }
    #[cfg(test)]
    if plan.facts.publication_work.scan_route_siblings {
        return None;
    }
    let guards = name_guards(plan);
    let site = (parent, arm);
    let kept = guards.kept.get(&site)?;
    // Each indexed guard a selection names explicitly reads this route's name.
    let name = arms.keys().find_map(|id| guards.names.get(id));
    let quiet = name
        .and_then(|name| guards.quiet.get(&(name.clone(), site)))
        .map_or(&[][..], Vec::as_slice);
    let mut candidates = Vec::with_capacity(kept.len() + quiet.len());
    let (mut a, mut b) = (kept.iter().peekable(), quiet.iter().peekable());
    while let Some(&id) = match (a.peek(), b.peek()) {
        (Some(x), Some(y)) if y < x => b.next(),
        (Some(_), _) => a.next(),
        (None, _) => b.next(),
    } {
        candidates.push(id);
    }
    Some(candidates)
}

// A settled sparse selection implicitly takes the false arm of indexed
// guards absent from its rows. Explicit arm maps keep their ordinary meaning.
pub(super) const SPARSE_NAME_GUARDS: u32 = u32::MAX;

pub(super) fn name_guards<'a>(plan: &'a Plan<'_>) -> &'a NameGuards {
    plan.facts.name_guards.get_or_init(|| {
        let mut guards = NameGuards::default();
        for (id, region) in plan.regions.iter().enumerate() {
            if region.kind != RegionKind::When {
                continue;
            }
            let id = id as u32;
            if let Some(name) = guarded_name(plan, &written_out(plan, region.subject)) {
                guards.one_page.insert(id, name.into());
            }
            if let Some(name) = direct_name_guard(plan, region.subject) {
                guards.by_name.entry(name.into()).or_default().push(id);
                guards.names.insert(id, name.into());
                guards.kept.entry((region.parent, region.arm)).or_default();
            } else if let Some(short_circuit) = route_name_guard(plan, region.subject, false) {
                guards.other.push(id);
                if short_circuit {
                    guards.short_circuit.insert(id);
                }
            }
        }
        // Component bodies and slot fills are reached through calls. The plan's
        // child index keeps their synthetic regions out of the document root.
        for (&site, kept) in &mut guards.kept {
            for (id, region) in plan.regions_at(site.0, site.1) {
                let quiet = guards.names.get(&(id as u32)).filter(|_| {
                    region
                        .arms
                        .iter()
                        .nth(1)
                        .is_none_or(|arm| plan.empty_arm(arm))
                });
                if let Some(name) = quiet {
                    guards
                        .quiet
                        .entry((name.clone(), site))
                        .or_default()
                        .push(id);
                } else {
                    kept.push(id);
                }
            }
        }
        guards
    })
}

/// The only route that can show this arm, if a guard identifies one.
pub(crate) fn one_page<'a>(plan: &'a Plan, arm: Option<exact_plan::ArmsId>) -> Option<&'a str> {
    let guards = &name_guards(plan).one_page;
    plan.lexical_arms(arm)
        .into_iter()
        .find_map(|(arm, region)| {
            let name = guards.get(&region.0)?;
            (plan.region(region).arms.iter().next() == Some(arm)).then_some(name.as_str())
        })
}

/// Whether every route shows a list. A guard on the route that `one_page` does not know counts
/// as showing neither of its arms.
pub(crate) fn every_page_lists(plan: &Plan) -> bool {
    *plan.facts.view.every_page_lists.get_or_init(|| {
        let guards = name_guards(plan);
        let mut names = plan.routes.iter().map(|route| plan.str(route.name));
        names.all(|name| {
            let arm = |id| match guards.one_page.get(id) {
                Some(own) => usize::from(own != name),
                None => usize::MAX,
            };
            let on_route = guards.names.keys().chain(&guards.other);
            let mut view = plan.selection();
            view.facts.route_arms = Some(on_route.map(|id| (*id, arm(id))).collect());
            crate::bindings::retained_each(&view)
        })
    })
}

/// The operations of an expression, with each derive it names replaced by its body.
fn written_out(plan: &Plan, code: Code) -> Vec<(Opcode, u64)> {
    let ops = |code| exact_plan::bytecode::instructions(plan.code(code)).flatten();
    ops(code)
        .flat_map(|op| match op.op {
            Opcode::LoadDerive => ops(plan.derives[op.args[0] as usize].body)
                .filter(|op| op.op != Opcode::Return)
                .collect(),
            _ => vec![op],
        })
        .map(|op| (op.op, op.args[0]))
        .collect()
}

pub(super) fn direct_name_guard<'a>(plan: &'a Plan<'_>, code: Code) -> Option<&'a str> {
    guarded_name(plan, &crate::plan::guard_ops(plan, code)?)
}

/// The route name that a guard compares with the current one.
pub(super) fn guarded_name<'a>(plan: &'a Plan<'_>, ops: &[(Opcode, u64)]) -> Option<&'a str> {
    use Opcode::{Call, Eq, Field, LoadSlot, Return, Str};
    let name = match ops {
        [(LoadSlot, slot), (Call, top), (Field, 1), (Str, name), (Eq, _), (Return, _)]
        | [(Str, name), (LoadSlot, slot), (Call, top), (Field, 1), (Eq, _), (Return, _)]
            if *top == Stdlib::Top as u64
                && plan.router.is_some_and(|id| u64::from(id.0) == *slot) =>
        {
            *name as usize
        }
        _ => return None,
    };
    plan.strings.get(name)
}

pub(crate) fn unmatched_name_guard(plan: &Plan, id: u32) -> bool {
    plan.facts.route_arms.as_ref().is_some_and(|arms| {
        arms.contains_key(&SPARSE_NAME_GUARDS)
            && !arms.contains_key(&id)
            && name_guards(plan).names.contains_key(&id)
    })
}

pub(super) fn template_selection(
    plan: &Plan,
    mut arms: BTreeMap<u32, usize>,
) -> BTreeMap<u32, usize> {
    let guards = name_guards(plan);
    arms.retain(|id, _| !guards.short_circuit.contains(id));
    arms
}

// A split may leave state-dependent paths in the view. Only the false paths
// whose tracked reads depend on the route name alone can exclude a route.
pub(super) fn route_name_guard(plan: &Plan, code: Code, split: bool) -> Option<bool> {
    // A literal prop comparison is also fixed for the cold session, but
    // only a router read (possibly through a derive) ties a guard to a route.
    // Short-circuit and/or save an operand in a local.
    let router = u64::from(plan.router?.0);
    let mut reads_router = false;
    let mut short_circuit = false;
    for i in active::walk(plan, vec![code]) {
        match i.op {
            Opcode::LoadSlot if i.args[0] == router => reads_router = true,
            Opcode::BindLocal => short_circuit = true,
            Opcode::Field if i.args[0] == 1 => {}
            Opcode::Call => match Stdlib::from_wire(i.args[0] as u8) {
                Some(Stdlib::Top | Stdlib::StartsWith | Stdlib::EndsWith) => {}
                Some(Stdlib::Slice) if split => {}
                _ => return None,
            },
            Opcode::LoadDerive if !split || plan.derives[i.args[0] as usize].owner.is_none() => {}
            Opcode::LoadSlot | Opcode::Number | Opcode::Neg if split => {}
            Opcode::Str
            | Opcode::Bool
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Not
            | Opcode::LoadLocal
            | Opcode::DropLocal
            | Opcode::Jump
            | Opcode::JumpIfFalse
            | Opcode::Return => {}
            _ => return None,
        }
    }
    (reads_router && (!split || only_route_names(plan, code, router))).then_some(short_circuit)
}

/// The arms that a live page draws, and the names of the routes whose views it leaves out.
pub(crate) type LiveViews = (BTreeMap<u32, usize>, BTreeSet<String>);

/// The view of a page's own route alone. Another route has the same view if each guard in it decides
/// the same there. `documents` has the address of each document.
pub(crate) fn own_view(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    documents: &[(String, String)],
) -> LiveViews {
    let arms = selection(plan, runner);
    let guards = name_guards(plan);
    let arm = |arms: &BTreeMap<u32, usize>, id: u32| {
        let named = guards.names.contains_key(&id).then_some(1);
        arms.get(&id).copied().or(named)
    };
    let mut view = plan.selection();
    view.facts.route_arms = Some(arms.clone());
    let mut reached: Vec<_> = guards.names.keys().chain(&guards.other).copied().collect();
    reached.retain(|&id| {
        let region = &plan.regions[id as usize];
        included(&view, region.parent, region.arm)
    });
    let others = (plan.routes.iter().zip(route_selections(plan, documents)))
        .filter(|(_, other)| {
            (other.as_ref())
                .is_some_and(|other| reached.iter().any(|&id| arm(other, id) != arm(&arms, id)))
        })
        .map(|(route, _)| plan.str(route.name).to_owned())
        .collect();
    (arms, others)
}

/// The arms that each route selects. A route without a document has none.
fn route_selections<'a>(
    plan: &'a Plan,
    documents: &[(String, String)],
) -> &'a [Option<BTreeMap<u32, usize>>] {
    plan.facts.route_selections.get_or_init(|| {
        let mut selections = vec![None; plan.routes.len()];
        for (url, _) in documents {
            let route = plan
                .route_pattern(url)
                .or_else(|| plan.route_index().fallback());
            let Some(selected) = route.map(|route| &mut selections[route]) else {
                continue;
            };
            if selected.is_none() {
                *selected = plan.boot(url).ok().map(|page| selection(plan, &page));
            }
        }
        selections
    })
}

/// What a page does about a route whose view is left out: its links leave the route to the browser, and
/// after a guard has opened it, the commit loads its document.
pub(crate) fn skip_undrawn(plan: &Plan) -> [String; 2] {
    let names = &plan.facts.undrawn_routes;
    if names.is_empty() {
        return Default::default();
    }
    let names = serde_json::json!(names);
    let link = format!("if({names}.includes(routeURL(destination).row.name))return;");
    let commit = if plan.route_guards.is_empty() {
        String::new()
    } else {
        format!("if({names}.includes(top[1]))location.reload();")
    };
    [link, commit]
}

/// The arms of a guarded live page beside documents whose Markdown differs, which no live view can
/// draw. It leaves out the views of the other `pages=` routes. If such Markdown is still there, it
/// keeps the view of its own route alone.
pub(crate) fn beside_documents(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    documents: &[(String, String)],
) -> LiveViews {
    let own = route_name(runner).ok();
    let published: BTreeSet<_> = (plan.routes.iter())
        .filter(|route| crate::static_pages::is_static_pages_route(plan, route))
        .map(|route| plan.str(route.name))
        .filter(|&name| own.as_deref() != Some(name))
        .collect();
    let names = &name_guards(plan).names;
    let arms: BTreeMap<_, _> = names
        .iter()
        .filter(|(_, name)| published.contains(name.as_str()))
        .map(|(&id, _)| (id, 1))
        .collect();
    if draws_markdown(plan, &arms) {
        let others = arms.keys().map(|id| names[id].clone()).collect();
        (arms, others)
    } else {
        own_view(plan, runner, documents)
    }
}

/// Whether a live view of the page can draw all of its Markdown.
pub(crate) fn has_live_view(plan: &Plan, runner: &DevStyleSnapshot) -> bool {
    draws_markdown(plan, &selection(plan, runner))
}

fn draws_markdown(plan: &Plan, arms: &BTreeMap<u32, usize>) -> bool {
    let mut view = plan.selection();
    view.facts.route_arms = Some(arms.clone());
    plan.view_nodes()
        .all(|(id, node)| !emitted_node(&view, &node) || crate::markup::content(plan, id).is_ok())
}

pub(crate) fn selection(plan: &Plan, runner: &DevStyleSnapshot) -> BTreeMap<u32, usize> {
    let guards = name_guards(plan);
    if guards.names.is_empty() && guards.other.is_empty() {
        return BTreeMap::new();
    }
    let name = route_name(runner).ok();
    #[cfg(test)]
    let name = name.filter(|_| !plan.facts.publication_work.scan_name_guards);
    let indexed = name.as_deref().and_then(|name| guards.by_name.get(name));
    let mut selected: BTreeMap<_, _> = guards
        .other
        .iter()
        .chain(indexed.into_iter().flatten())
        .chain(
            name.is_none()
                .then_some(guards.names.keys())
                .into_iter()
                .flatten(),
        )
        .filter_map(|&id| {
            // These guards only read the root router's current route name.
            #[cfg(test)]
            {
                let count = &plan.facts.publication_work.name_guard_evaluations;
                count.set(count.get() + 1);
            }
            let subject = plan.regions[id as usize].subject;
            let value = runner
                .roots()
                .first()
                .and_then(|&view| runner.eval_at_view(view, subject).ok())
                .or_else(|| runner.eval_root(subject).ok())?;
            let Value::Bool(value) = value else {
                return None;
            };
            Some((id, usize::from(!value)))
        })
        .collect();
    if name.is_some() && !guards.names.is_empty() {
        selected.insert(SPARSE_NAME_GUARDS, 0);
    }
    #[cfg(test)]
    {
        let count = &plan.facts.publication_work.name_guard_selections;
        count.set(count.get() + selected.len());
    }
    selected
}
