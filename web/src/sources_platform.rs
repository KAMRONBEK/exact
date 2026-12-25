//! The resources a page answers from host observations, and their placeholders.
use super::*;

/// Host observations answered by the standalone document.
pub(crate) fn platform(plan: &exact_plan::Plan, row: &exact_plan::ResourcesRow) -> bool {
    matches!(
        plan.str(row.source),
        exact_plan_analysis::viewport::SOURCE
            | crate::wall_time::SOURCE
            | exact_plan_analysis::page::SOURCE
            | "exactGeometry"
            | "exactNativeChain"
    )
}
/// Whether a route guard reads the page, the viewport or the time.
pub(crate) fn guards_read(plan: &Plan) -> bool {
    (plan.route_guards.iter())
        .flat_map(|guard| plan.route_guard_resource_ids(guard))
        .any(|id| platform(plan, &plan.resources[id as usize]))
}
pub(crate) fn subscription_only(plan: &Plan) -> bool {
    !plan.facts.development
        && plan.router.is_none()
        && plan.fetches.is_empty()
        && plan.mutations.is_empty()
        && plan.timers.is_empty()
        && !plan.resources.is_empty()
        && plan.resources.iter().all(|r| platform(plan, r))
}

pub(crate) fn platforms(plan: &Plan) -> bool {
    plan.resources.iter().any(|r| platform(plan, r))
}

/// Native and browser names share the runner's field inventory. An unavailable
/// browser fact is refused before publication rather than guessed.
pub(crate) fn omit_unread_viewport(plan: &mut exact_plan::Plan) {
    use exact_plan::Operand;
    let mut bodies = std::collections::BTreeSet::new();
    // Lowered comparisons remain in the bytecode pool after their bindings
    // become literals. Only a reachable read needs a viewport subscription.
    if plan
        .resources
        .iter()
        .any(|r| plan.str(r.source) == exact_plan_analysis::viewport::SOURCE)
    {
        plan.each_code(&mut |body| {
            bodies.insert((body.offset, body.len));
        });
    } else {
        bodies.insert((0, plan.code_len() as u32));
    }
    let code = bodies.into_iter().flat_map(|(start, len)| {
        exact_plan::bytecode::instructions_of(plan.code_at(Code { offset: start, len }))
            .map(move |instruction| instruction.map(|i| (start as usize, i)))
    });
    let Ok(code) = code.collect::<Result<Vec<_>, _>>() else {
        return;
    };
    let mut read = std::collections::BTreeSet::new();
    let mut references = Vec::new();
    for (start, i) in code {
        let mut offset = start + i.pc + 1;
        for (operand, arg) in i.op.operands().iter().zip(i.args) {
            if *operand == Operand::Idx("resources") {
                read.insert(arg as usize);
                references.push((offset, arg as usize));
            }
            offset += match operand {
                Operand::U8 | Operand::Enum(_) => 1,
                Operand::U16 => 2,
                Operand::F64 => 8,
                _ => 4,
            };
        }
    }
    read.extend(
        plan.resources
            .iter()
            .filter_map(|r| r.placeholder.map(|id| id.0 as usize)),
    );
    read.extend(
        plan.mutation_refreshes
            .iter()
            .map(|r| r.resource.0 as usize),
    );
    let mut next = 0_u32;
    let map = plan
        .resources
        .iter()
        .enumerate()
        .map(|(id, row)| {
            if read.contains(&id) || !platform(plan, row) {
                let index = next;
                next += 1;
                Some(index)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for (offset, old) in references {
        plan.code_mut()[offset..offset + 4].copy_from_slice(&map[old].unwrap().to_le_bytes());
    }
    for row in &mut plan.resources {
        if let Some(id) = &mut row.placeholder {
            id.0 = map[id.0 as usize].unwrap();
        }
    }
    for row in &mut plan.mutation_refreshes {
        row.resource.0 = map[row.resource.0 as usize].unwrap();
    }
    for row in &mut plan.resource_pages {
        row.resource.0 = map[row.resource.0 as usize].unwrap();
    }
    renumber_guards(plan, |id| map[id as usize]);
    let mut id = 0;
    plan.resources.retain(|_| {
        let keep = map[id].is_some();
        id += 1;
        keep
    });
}

/// The sources of the guards that a request answers.
pub(crate) fn guard_sources(plan: &Plan) -> std::collections::BTreeSet<u32> {
    (plan.route_guards.iter())
        .flat_map(|guard| plan.route_guard_resource_ids(guard))
        .filter(|&id| !platform(plan, &plan.resources[id as usize]))
        .collect()
}

/// Whether a guard waits for an answer. The plan keeps the slot of the wait after the publisher has
/// written the only answer into the app.
pub(crate) fn guards_wait(plan: &Plan) -> bool {
    let mut guards = plan.route_guards.iter();
    guards.any(|guard| !plan.route_guard_resources(&guard).is_empty())
}

/// Gives the guards the new places of their sources. A source without a place has a fixed answer,
/// so no guard waits for it.
pub(crate) fn renumber_guards(plan: &mut exact_plan::Plan, place: impl Fn(u32) -> Option<u32>) {
    for guard in 0..plan.route_guards.len() {
        let ids = plan.route_guard_resources(&plan.route_guards[guard]);
        let ids = ids.into_iter().filter_map(&place).map(|id| id.to_string());
        let ids = ids.collect::<Vec<_>>().join(",");
        plan.route_guards[guard].resources = crate::admission::auth::intern(plan, &ids);
    }
}

pub(super) const VIEWPORT_PLACEHOLDER_REFUSAL: &str =
    "exactViewport cannot use a placeholder. Remove the else clause";

pub(crate) fn viewport_placeholder(row: &exact_plan::ResourcesRow) -> bool {
    row.placeholder.is_some() || row.placeholder_value.len != 0
}

pub(super) fn viewport_size(name: &str) -> Option<&'static str> {
    match name {
        "width" => Some("Math.round(innerWidth)"),
        "height" => Some("Math.round(innerHeight)"),
        _ => None,
    }
}
