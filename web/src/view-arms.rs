//! Route, conditional and keyed arms share the lexical layout used by the view.
use crate::control_emission::{choose, optional};
use crate::{
    census::Census,
    expr::Scope,
    plan::Plan,
    shapes::{capture, environment},
};
use exact_plan::{ArmsId, RegionKind, RegionsId};

pub(super) fn initializers(
    plan: &Plan,
    owner: ArmsId,
    census: &mut Census,
    scope: &Scope,
) -> Vec<String> {
    let mut initializers = Vec::new();
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.arm_emissions);
    let locals = plan.local_slots(owner);
    if locals.is_empty() {
        return initializers;
    }
    if scope.instances
        || locals.iter().any(|&(_, id)| plan.delayed_slot(id as usize))
        || plan
            .component_def_frames
            .iter()
            .any(|df| df.slots.len > 0 && plan.component_def(df.def).arm == owner)
    {
        // Mark a wide row once. These defaults are constant, so a field
        // first read after the mount has the same value as at the mount.
        if locals.len() >= 32
            && plan.repeated(Some(owner))
            && plan.direct_local_defaults()
            && !locals
                .iter()
                .any(|&(_, id)| crate::active::reached(plan).reports.contains_key(&id))
            && plan.router.is_none()
            && plan.component_def_timers.is_empty()
            && plan.conditional_mutations().is_empty()
            // `visitSlot` looks for a private cell at each slot that a request reads.
            && plan.visit_inputs.is_empty()
            && !plan
                .slots
                .iter()
                .enumerate()
                .any(|(id, slot)| slot.owner.is_some() && plan.delayed_slot(id))
        {
            let first = locals[0].0;
            let mut rows = plan.facts.local_rows.borrow_mut();
            rows.extend(locals.iter().map(|&(i, _)| (i, first)));
            return vec![format!("routeLocal({first},k)")];
        }
        for &(i, id) in locals {
            let slot = &plan.slots[id as usize];
            let mutation = plan.conditional_mutations().get(&id);
            if let Some(report) = crate::reports::mount(plan, census, scope, id, i) {
                initializers.push(report);
                continue;
            }
            initializers.push(if let Some(&index) = mutation {
                if plan.mutation_status(index).is_some() {
                    let args = environment(plan, scope).join(",");
                    format!("routeLocal({i},k).args=[{args}]")
                } else {
                    format!("routeLocal({i},k).mutation={index}")
                }
            } else if plan.delayed_slot(id as usize) {
                let value = crate::list_maximum::admit(
                    plan,
                    slot.ty,
                    census.expression(plan, slot.init, scope, &format!("slot:{id}")),
                    plan.str(slot.name),
                );
                format!("routeLocal({i},k,()=>{value})")
            } else if plan.direct_local_defaults() {
                format!("routeLocal({i},k,()=>s{i})")
            } else {
                format!("routeLocal({i},k)")
            });
        }
    }
    initializers
}

// A sibling push replaces the tab's stack. A visit that reads no more of the tab than its
// name can keep its descriptor and membership inputs on the same lexical values. These are
// the visit's outer items then, without the stack.
fn without_stack(
    plan: &Plan,
    scope: &Scope,
    visit: RegionsId,
    index: bool,
) -> Option<&'static str> {
    let tab = crate::route_scroll::entry_tabs(plan, visit).flatten()?;
    let reads = plan.facts.outer_item_reads.borrow();
    let named = match reads.get(&(tab, visit)) {
        None => false,
        Some(fields) if fields.iter().eq([&Some(0)]) => true,
        Some(_) => return None,
    };
    if !scope.only_item_frame(tab) {
        return None;
    }
    // A surrounding declaration can read the tab from its own scope even
    // when the visit only reads the declaration's result.
    let inherited = |owner: Option<ArmsId>| {
        owner.is_some_and(|arm| scope.in_region_scope(plan.arm(arm).region))
    };
    if plan.slots.iter().any(|slot| inherited(slot.owner))
        || plan.derives.iter().any(|derive| inherited(derive.owner))
    {
        return None;
    }
    Some(match (named, index) {
        (false, false) => ",[],",
        (false, true) => ",items.map((v,i)=>i%2?v:undefined)",
        (true, _) => ",items.map((v,i)=>i?v:[v[0]])",
    })
}

fn group_field(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<(u64, Option<u64>)> {
    use exact_plan::{Opcode, TypeKind};
    // Follow aliases of the list or a containing record. A declaration
    // addresses the rows in its own scope, even across intervening loops.
    let mut base = plan.region(row).subject;
    let mut offset = 0;
    // When an alias names the whole group, the last field taken from it holds the rows.
    let mut chosen = None;
    for _ in 0..plan.derives.len() {
        let load = crate::plan::direct(plan, base).or_else(|| {
            let [load, field] = crate::plan::pair(plan, base)?;
            (field.op == Opcode::Field).then(|| {
                chosen = Some(field.args[0]);
                load
            })
        });
        let Some(op) = load.filter(|op| op.op == Opcode::LoadDerive) else {
            break;
        };
        let d = &plan.derives[op.args[0] as usize];
        base = d.body;
        offset = scope.owner_offset(plan, d.owner).ok()?;
    }
    // The full group is still available to the list expression, including any filter or slice.
    let mut ops = exact_plan::bytecode::instructions(plan.code(base));
    let load = ops.next()?.ok()?;
    if load.op != Opcode::LoadItem {
        return None;
    }
    let depth = load.args[0] + u64::from(offset);
    let field = ops.next()?.ok()?;
    if field.op == Opcode::Return {
        return Some((depth, chosen));
    }
    if field.op != Opcode::Field {
        return None;
    }
    // A longer expression can also start with a scalar field, such as the count of a range.
    if ops.next()?.ok()?.op != Opcode::Return {
        let item = plan.item_type(scope.frame_region(depth)?)?;
        let ty = plan.field_type(item, field.args[0] as usize)?;
        if plan.type_(ty).kind != TypeKind::List {
            return None;
        }
    }
    Some((depth, Some(field.args[0])))
}

fn group_depth(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<u64> {
    use exact_plan::{Opcode, TypeKind};
    let reads = plan.facts.outer_item_reads.borrow();
    let used = |group, field| {
        reads
            .get(&(group, row))
            .is_some_and(|fields| fields.contains(&field))
    };
    if let Some((depth, field)) = group_field(plan, scope, row) {
        return (!used(scope.frame_region(depth)?, field)).then_some(depth);
    }

    // An intervening loop can read the group's list in its own heading
    // without any of its child rows needing that list.
    for depth in 0.. {
        let group = scope.frame_region(depth)?;
        let parent = plan.region(group);
        match parent.kind {
            RegionKind::When => continue,
            RegionKind::Each => {}
            _ => return None,
        }
        let Some(load) = crate::plan::direct(plan, parent.subject) else {
            continue;
        };
        let id = load.args[0] as usize;
        let ty = match load.op {
            Opcode::LoadDerive => plan.derives[id].ty,
            Opcode::LoadSlot => plan.slots[id].ty,
            _ => continue,
        };
        let item = plan.type_(plan.type_(ty).elem?);
        let mut has_list = false;
        for (i, field) in item.fields.iter().enumerate() {
            if plan.type_(plan.field(field).ty).kind == TypeKind::List {
                if used(group, Some(i as u64)) {
                    return None;
                }
                has_list = true;
            }
        }
        if has_list {
            return Some(depth);
        }
    }
    None
}

// A key and body reading only a group label need not compare the entire
// list of siblings once per row. Project the group once, outside the loop.
fn group_inputs(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<String> {
    let depth = group_depth(plan, scope, row)?;
    let group = scope.frame_region(depth)?;
    if plan.region(group).kind != RegionKind::Each
        || crate::route_scroll::visits(plan, row).is_some()
        || crate::route_scroll::router_tabs(plan, group)
        || crate::route_scroll::visits(plan, group).is_some()
        || plan.presenting_stack(group).is_some()
    {
        return None;
    }
    let reads = plan.facts.outer_item_reads.borrow();
    let fields = reads.get(&(group, row));
    if !scope.uses_route_frames(plan) {
        // A standalone list passes its enclosing rows by name. Keep the
        // positions of indices and other rows when this group goes unread.
        if fields.is_some() {
            return None;
        }
        let name = scope.item(plan, depth)?;
        let mut env = environment(plan, scope);
        *env.iter_mut().find(|v| **v == name)? = "undefined".into();
        return Some(match env.as_slice() {
            [one] => format!(",{one}"),
            _ => format!(",[{}]", env.join(",")),
        });
    }
    let at = scope.frame_offset(plan, depth);
    let value = match fields {
        None => "undefined".into(),
        Some(fields) if fields.contains(&None) => return None,
        // Every child compares this record. Omit trailing unread fields
        // when the fields it needs already occupy the first positions.
        Some(fields)
            if fields.len() != 1 && (0..).zip(fields).all(|(i, &field)| field == Some(i)) =>
        {
            format!("v.slice(0,{})", fields.len())
        }
        // Keep each field at its original offset. Through index 11 even a
        // literal with only the last field filled is shorter than the map.
        Some(fields) if fields.last()? < &Some(12) => {
            let mut values = Vec::new();
            for &i in fields.iter().flatten() {
                values.resize_with(i as usize, || "0".to_owned());
                values.push(format!("v[{i}]"));
            }
            let record = format!("[{}]", values.join(","));
            if at == 0 {
                return Some(format!(",items.map((v,i)=>i?v:{record})"));
            }
            record
        }
        Some(fields) => {
            let used = fields
                .iter()
                .flatten()
                .map(|i| format!("j==={i}"))
                .collect::<Vec<_>>()
                .join("||");
            format!("v.map((x,j)=>{used}?x:undefined)")
        }
    };
    Some(format!(",items.map((v,i)=>i==={at}?{value}:v)"))
}

fn with_positions(subject: &str) -> String {
    format!("{subject}.map((v,i)=>[v,i])")
}

/// Whether an arm holds one cached row and nothing else.
fn lone_kept(expr: &str) -> bool {
    let row = expr
        .strip_prefix("[kept('n")
        .and_then(|row| row.strip_suffix(")]"))
        .and_then(|row| row.rsplit_once("],j"));
    row.is_some_and(|(inputs, body)| !inputs.contains("),") && body.parse::<u32>().is_ok())
}

#[allow(clippy::too_many_arguments, reason = "Grouping adds a one-use type.")]
pub(super) fn emit(
    plan: &Plan,
    census: &mut Census,
    scope: &Scope,
    id: usize,
    kind: RegionKind,
    subject: &str,
    key: impl FnOnce(&Scope) -> Result<String, String>,
    item: &str,
    index: Option<&str>,
    arms: &[(Option<String>, Scope)],
    lazy: Option<crate::list_window::Window>,
) -> Result<String, String> {
    let joined = scope.uses_route_frames(plan);
    // A route selector keeps a named function in every document, so that a split page and a whole
    // one number their functions alike.
    let direct =
        joined && !census.development && !crate::regions::RouteTargets::candidate(plan, id);
    // Shared route modules and whole documents must agree on every sibling ID.
    let compact = !census.development && plan.router.is_none();
    let env = environment(plan, scope);
    let params: String = env.iter().map(|name| format!(",{name}")).collect();
    // A condition binds no row. Keep short branches in the caller unless the
    // loader can move views to route modules. Split panes use one document.
    let inline = kind == RegionKind::When
        && joined
        && !scope.root_text
        && !census.development
        && *plan.facts.inline_arms.get_or_init(|| {
            crate::routes::split::selected(plan) || !crate::regions::data_blockers(plan).is_empty()
        });
    let mut render = |expr: &Option<String>, arm: &Scope, args: &str| {
        let Some(expr) = expr else {
            return "[]".to_owned();
        };
        if expr == "[]" || (inline && crate::expr::fns::written_len(plan, expr) <= 128) {
            return expr.clone();
        }
        let names = environment(plan, arm);
        // The arm of a condition has the names of the view around it, so a lone row needs no call.
        if direct && args == params && names == env && lone_kept(expr) {
            return expr.clone();
        }
        let mut params = vec!["k".to_owned()];
        params.extend(names);
        let (params, body) = (params.join(","), format!("return {expr}"));
        let name = if census.route_targets.contains(id) {
            census.view_functions.declare_view(&params, &body)
        } else {
            census.view_functions.declare(&params, &body)
        };
        format!("{name}(k{args})")
    };
    // The documents together determine the routes that can select this arm.
    let selects = |census: &mut Census, yes: &str| {
        if census.route_targets.contains(id) {
            if let Some((arm, _)) = yes.split_once('(') {
                census.select_route(subject, arm, id);
            }
        }
    };
    let got = match (kind, arms) {
        (RegionKind::When, arms) => {
            let mut side = |index: usize| match arms.get(index) {
                Some((arm, scope)) => render(arm, scope, &params),
                None => "[]".into(),
            };
            if let Some(&branch) = plan.baked_arms().get(&RegionsId(id as u32)) {
                side(branch)
            } else {
                let (yes, no) = (side(0), side(1));
                if yes == "[]" && no == "[]" {
                    return Ok("...[]".into());
                }
                selects(census, &yes);
                format!("({subject}?{yes}:{no})")
            }
        }
        (RegionKind::Match, [(some, some_scope), (none, none_scope)]) => {
            let some_args = if joined {
                let position = choose(index.is_some(), ",undefined", "");
                format!(",[{item}{position},...items]")
            } else {
                format!("{params},{item}")
            };
            let some = render(some, some_scope, &some_args);
            let none = render(none, none_scope, &params);
            if some == "[]" && none == "[]" {
                return Ok("...[]".into());
            }
            let select = census.view_functions.declare(
                &format!("k{params},{item}"),
                &format!("return {item}===null?{none}:{some}"),
            );
            format!("{select}(k{params},{subject})")
        }
        (RegionKind::Each, [(arm, _)]) => {
            let item_scope = scope
                .with(Some(item.into()), index.map(str::to_owned), false)
                .in_region(id as u32);
            // In an indexed view each key would copy the parent array.
            let key_arguments = joined && index.is_some() && !census.development;
            let key_expr = if key_arguments {
                key(&item_scope.clone().key_arguments(plan, "a"))?
            } else {
                key(&item_scope)?
            };
            let row = RegionsId(id as u32);
            let unread = (joined && scope.instances)
                .then(|| without_stack(plan, scope, row, index.is_some()))
                .flatten();
            let parent = if let Some(items) = unread {
                items.into()
            } else if lazy.is_none()
                && (joined
                    || compact
                        && scope.component_def.is_none()
                        && crate::viewport_list::retained(plan, id))
            {
                group_inputs(plan, scope, row).unwrap_or_else(|| capture(plan, scope))
            } else {
                capture(plan, scope)
            };
            // After lowering the body and key we know which rows can move
            // without invalidating bindings that capture their frame.
            let omit_index = key_arguments
                && lazy.is_none()
                && !plan.facts.test_hooks
                && !plan.facts.index_reads.borrow().contains(&row);
            let index = index.filter(|_| !omit_index);
            // Published routes get the index from each. A window can
            // revisit a row outside that traversal, so it keeps the pair.
            let direct = super::range_rows::pass_index(plan) && lazy.is_none();
            let pair = index.filter(|_| !direct);
            let pattern = pair.map_or_else(|| item.into(), |i| format!("[{item},{i}]"));
            let argument = index
                .filter(|_| direct)
                .map_or_else(String::new, |i| format!(",{i}"));
            let layout = match (joined, env.as_slice()) {
                (true, _) => ",a".into(),
                (false, []) => String::new(),
                (false, [one]) => format!(",{one}"),
                (false, many) => format!(",[{}]", many.join(",")),
            };
            let frames = optional(joined, || {
                // Keep the slot so references to outer rows retain their offsets.
                let position = index
                    .or(omit_index.then_some("0"))
                    .map_or_else(String::new, |i| format!(",{i}"));
                format!("const items=[{item}{position},...a];")
            });
            // Match the lowered expression so a guard or a projection on an
            // outer frame can never be dropped with the unused parameters.
            let value = choose(joined && !key_arguments, "items[0]", item);
            let simple = super::range_rows::simple_key(&key_expr, value);
            // A single list outside a component has no other key function to share.
            let share = !census.development
                && (joined || scope.component_def.is_some() || multiple_lists(plan));
            let key = if share && index == Some(key_expr.as_str()) {
                if direct {
                    census.view_functions.declare("v,s,i", "return i")
                } else {
                    census.view_functions.declare("v", "return v[1]")
                }
            } else if let Some(path) = simple.filter(|_| share) {
                let value = choose(pair.is_some(), "v[0]", "v");
                census
                    .view_functions
                    .declare("v", &format!("return {value}{path}"))
            } else {
                // Calls to a derived value can still pass the complete frame.
                let key_frames = choose(!key_arguments || key_expr.contains("items"), &frames, "");
                census.view_functions.declare(
                    &format!("{pattern},[k{layout}]{argument}"),
                    &format!("{key_frames}return {key_expr}"),
                )
            };
            let compared = plan.facts.compared_rows.borrow();
            let instance = if scope.qualified_keys {
                if compared.contains_key(&id) {
                    // A root item supplies the complete key. Its numeric spelling
                    // and occurrence count need no further JSON escaping.
                    format!(
                        r#"typeof {item}==='number'?'[[{id},"'+key+'"]]':JSON.stringify([[{id},key]])"#
                    )
                } else if compact && scope.component_def.is_some() {
                    format!("parentKey.slice(0,-1)+',[{id},'+JSON.stringify(key)+']]'")
                } else if compact
                    && (plan.facts.release_single_session || !plan.component_uses.is_empty())
                    && plan.keyed_fills().is_empty()
                    && !plan
                        .lexical_arms(plan.regions[id].arm)
                        .into_iter()
                        .any(|(_, region)| plan.region(region).kind == RegionKind::Each)
                {
                    format!("'[[{id},'+JSON.stringify(key)+']]'")
                } else if plan.facts.tx_split || plan.facts.release_single_session {
                    format!(
                        "(parentKey?parentKey.slice(0,-1)+',':'[')+'[{id},'+JSON.stringify(key)+']]'"
                    )
                } else {
                    format!("JSON.stringify([...JSON.parse(parentKey||'[]'),[{id},key]])")
                }
            } else {
                format!("'r{id}:'+key")
            };
            let parent_key = choose(
                joined && plan.facts.parent_keys.borrow().contains(&row),
                "items.parent=parentKey;",
                "",
            );
            let arm = arm.as_deref().unwrap_or("[]");
            let mut row_function = |value: &str| {
                census.view_functions.declare(
                    &format!("{pattern},key,[parentKey{layout}]{argument}"),
                    &format!("const k={instance};{frames}{parent_key}return {value}"),
                )
            };
            let row = row_function(arm);
            if let Some(window) = lazy {
                census.list_windows.include_lazy(window, plan);
                // A row out of view keeps its height without a new drawing while these stay the same.
                let inputs = if window.row_content() {
                    let (_, row_scope) = &arms[0];
                    let deps = plan
                        .facts
                        .binding_graph
                        .get()
                        .then(|| crate::bindings::row_plan(plan, window.row_root, row_scope))
                        .transpose()?;
                    match deps {
                        Some(row) => {
                            let values = crate::shapes::inputs(plan, row_scope, row.deps);
                            let name = row_function(&values);
                            format!(",{name}")
                        }
                        None => ",null".into(),
                    }
                } else {
                    String::new()
                };
                let labelled = match window.section_gap {
                    Some(gap) => {
                        let shown = gap.labelled(plan, &item_scope)?;
                        let name = census.view_functions.declare(
                            &format!("{pattern},[k{layout}]"),
                            &format!("{frames}return {shown}"),
                        );
                        format!(",{name}")
                    }
                    None => String::new(),
                };
                return Ok(format!(
                    "windowEach({subject},{key},{row},[k{parent}],'n{}',{id},{}{inputs}{labelled})",
                    window.row_root,
                    usize::from(window.item_only_key)
                ));
            }
            let mut list_expr = match pair {
                Some(_) => with_positions(subject),
                None => subject.to_owned(),
            };
            if census.data_regions {
                if let Some(gate) = crate::regions::data_split::tab_panel_active_expr(
                    plan,
                    RegionsId(id as u32),
                    scope,
                ) {
                    list_expr = format!("(({gate})?{list_expr}:[])");
                }
            }
            if let Some(slots) = compared.get(&id) {
                let selectors = crate::resource::comma(slots.iter().map(|s| format!("s{s}")));
                let source = super::range_rows::filter_source(plan, id)
                    .filter(|id| plan.facts.derive_functions.borrow().contains_key(id))
                    .map(|id| {
                        plan.facts.filtered_rows.set(true);
                        format!(",deriveCache.get('d|{id}|')?.value")
                    })
                    .unwrap_or_default();
                format!(
                    "viewportEach({id},[{selectors}],{list_expr},{key},{row},[k{parent}]{source})"
                )
            } else {
                format!("each({list_expr},{key},{row},[k{parent}])")
            }
        }
        _ => return Err("resource region beyond keyed each and option match".into()),
    };
    Ok(format!("...{got}"))
}

fn multiple_lists(plan: &Plan) -> bool {
    *plan.facts.multiple_lists.get_or_init(|| {
        plan.regions
            .iter()
            .filter(|r| r.kind == RegionKind::Each)
            .nth(1)
            .is_some()
    })
}

pub(crate) fn repeat_keys_qualified(plan: &Plan, instances: bool, census: &Census) -> bool {
    // A path captured before the first link must also identify the row in its route template.
    if plan.facts.variable_address
        || plan.facts.tx_split && crate::url_inputs::needed(plan)
        || plan.facts.cold_region.is_some()
        || census.region_template && !plan.facts.tx_split
        || census.session_selection && !plan.component_uses.is_empty()
        || crate::control::submit::repeated(plan)
    {
        return true;
    }
    let joined = crate::routes::joined(plan);
    if joined && !crate::expr::indexed(plan) {
        instances
    } else {
        crate::bindings::scoped(plan)
            || plan.component_def_frames.iter().any(|df| df.slots.len > 0)
            || plan
                .slots
                .iter()
                .enumerate()
                .any(|(id, s)| {
                    s.owner.is_some()
                        && (joined || plan.delayed_slot(id) || plan.keyed_fills_around(s.owner) > 0)
                })
            // Repeated children can also read state that belongs to an arm around their call.
            || plan.keyed_fill_arms().any(|arm| plan.slots.iter().any(|s| s.owner == Some(arm)))
    }
}

/// A region whose rows are ready to lower: what its arms and the row around them share.
struct Region {
    id: usize,
    subject: String,
    /// The names of the row and of its index.
    item: String,
    index: Option<String>,
    /// The parameter of a function over the rows: the row, or the row with its index.
    param: String,
    /// The subject is a row that is already drawn.
    reader: bool,
    joined: bool,
    inputs: Option<crate::viewport_list::Inputs>,
}

enum Entered {
    Skipped,
    /// The rows are the whole view.
    Whole(String),
    Region(Box<Region>),
}

type Arms = Vec<(Option<String>, Scope)>;

/// Emits the regions of a view. The stack holds this frame under every region
/// around a view site, so the work before and after the arms is in functions of its own.
pub(super) fn regions(
    view: super::View<'_>,
    census: &mut Census,
    lazy_window: Option<crate::list_window::Window>,
    rows: &mut super::Rows,
) -> super::Checked<Option<String>> {
    let (plan, split) = (view.plan, view.split);
    for id in regions_of(view, census) {
        let region = match enter(view, census, lazy_window, id, rows)? {
            Entered::Skipped => continue,
            Entered::Whole(body) => return Ok(Some(body)),
            Entered::Region(region) => region,
        };
        let listed = plan.regions[id].arms;
        let mut arms = Arms::with_capacity(listed.len as usize);
        for arm in listed.iter() {
            if enter_arm(view, census, &region, arm, &mut arms) {
                let (body, inner) = arms.last_mut().expect("the entered arm");
                *body = Some(super::nested(plan, None, Some(arm), census, inner, split)?);
            }
        }
        // A fixed condition binds no item. Its chosen arm supplies the whole
        // array if there are no siblings or enclosing locals to initialize.
        if let Some(&branch) = plan.baked_arms().get(&RegionsId(id as u32)) {
            if view.scope.flat
                && !view.scope.root_text
                && (view.parent.is_some()
                    || view.arm.is_some_and(|a| plan.local_slots(a).is_empty()))
                && plan.sole_children(view.parent, view.arm) == Some((&[], &[id]))
            {
                return Ok(arms[branch].0.take());
            }
        }
        leave(view, census, lazy_window, &region, arms, rows)?;
    }
    Ok(None)
}

/// The regions to visit. A sparse selection visits only the route guards its own
/// route can emit here.
#[inline(never)]
fn regions_of(view: super::View<'_>, census: &Census) -> Vec<usize> {
    let super::View {
        plan, parent, arm, ..
    } = view;
    census
        .shared_region_url
        .then(|| crate::regions::route_candidates(plan, parent, arm))
        .flatten()
        .unwrap_or_else(|| plan.regions_at(parent, arm).map(|(id, _)| id).collect())
}

/// Lowers what a region reads before its arms.
#[inline(never)]
fn enter(
    view: super::View<'_>,
    census: &mut Census,
    lazy_window: Option<crate::list_window::Window>,
    id: usize,
    rows: &mut super::Rows,
) -> super::Checked<Entered> {
    use super::range_rows;
    let super::View {
        plan, scope, split, ..
    } = view;
    let region = &plan.regions[id];
    #[cfg(test)]
    {
        let count = &plan.facts.publication_work.route_candidates;
        count.set(count.get() + 1);
    }
    let selected = plan.route_arm(id as u32);
    // A selected route's empty arms add no rows. Their guards are pure
    // route-name reads, so other routes add no code to this view.
    if (census.shared_region_url || plan.facts.tx_split || census.region_template)
        && selected.is_some_and(|index| {
            region
                .arms
                .iter()
                .nth(index)
                .is_none_or(|arm| plan.empty_arm(arm))
        })
    {
        return Ok(Entered::Skipped);
    }

    let baked_row = crate::markup::row::subject(census, id as u32);
    let reader = baked_row.is_some();
    let page = lazy_window
        .filter(|window| !reader && window.item_only_key)
        .and_then(|_| crate::derive::page_view(plan, region.subject));
    let subject = if let Some(subject) = baked_row {
        subject
    } else if let Some(ref view) = page {
        census.list_windows.pages = true;
        view.clone()
    } else {
        match plan.baked_arms().get(&exact_plan::RegionsId(id as u32)) {
            Some(&branch) => {
                let Some(arm) = region.arms.iter().nth(branch) else {
                    return Ok(Entered::Skipped);
                };
                if plan.empty_arm(arm) {
                    return Ok(Entered::Skipped);
                }
                (branch == 0).to_string()
            }
            None => census.expression(plan, region.subject, scope, &format!("region:{id}")),
        }
    };
    let joined = scope.uses_route_frames(plan);
    let item = scope.next(joined);
    let index = crate::expr::indexed(plan).then(|| format!("x{}", item.trim_start_matches('v')));
    // A lazy window pairs its own rows. Other flat lists wait until the key and body are known.
    let (subject, param) = match &index {
        Some(x) if !scope.flat && region.kind == RegionKind::Each && lazy_window.is_none() => {
            (with_positions(&subject), format!("[{item},{x}]"))
        }
        _ => (subject, item.clone()),
    };
    if scope.flat
        && scope.qualified_keys
        && !split
        && !reader
        && !(joined && index.is_some())
        && (joined || range_rows::viewport_text(plan, id) || range_rows::passive_views(plan, id))
    {
        match range_rows::emit(plan, census, scope, id, &subject)? {
            Some(range_rows::Output::Children(value)) => return Ok(Entered::Whole(value)),
            Some(range_rows::Output::Entry(value)) => {
                rows.push((region.order, value));
                return Ok(Entered::Skipped);
            }
            None => {}
        }
    }
    Ok(Entered::Region(Box::new(Region {
        id,
        subject,
        item,
        index,
        param,
        reader,
        joined,
        inputs: crate::viewport_list::inputs(plan, id, scope)?,
    })))
}

/// Adds the next arm, and answers whether its body is still to lower.
#[inline(never)]
fn enter_arm(
    view: super::View<'_>,
    census: &mut Census,
    region: &Region,
    arm: ArmsId,
    arms: &mut Arms,
) -> bool {
    let super::View { plan, scope, .. } = view;
    if !crate::regions::included(plan, None, Some(arm))
        || census.literal_regions && plan.empty_arm(arm)
    {
        let empty = (!census.literal_regions).then(|| "[]".to_owned());
        arms.push((empty, scope.clone()));
        return false;
    }
    let mut inner = scope.clone().in_arm(plan, arm);
    if scope.flat && !plan.facts.development && scope.uses_route_frames(plan) {
        // A condition adds no row, so its children still see the enclosing list.
        if plan.regions[region.id].kind != RegionKind::When {
            inner.enclosing_list = region.inputs.as_ref().map(|inputs| inputs.list.clone());
        }
        // The list has already compared these inputs. Rows add their
        // own item, except when they omit part of the outer frame.
        let row = RegionsId(region.id as u32);
        if region.inputs.is_some()
            && !(scope.instances && without_stack(plan, scope, row, false).is_some())
            && group_inputs(plan, scope, row).is_none()
        {
            inner.enclosing_kept = region.inputs.as_ref().map(|inputs| inputs.rows.clone());
        }
    }
    let body = census.take_view_part(arm);
    let pending = body.is_none();
    arms.push((body, inner));
    pending
}

/// Formats a region around its lowered arms.
#[inline(never)]
fn leave(
    view: super::View<'_>,
    census: &mut Census,
    lazy_window: Option<crate::list_window::Window>,
    region: &Region,
    arms: Arms,
    rows: &mut super::Rows,
) -> super::Checked<()> {
    let super::View { plan, scope, .. } = view;
    let Region {
        id,
        subject,
        item: v,
        index,
        param: row,
        reader,
        joined,
        inputs,
    } = region;
    let (id, reader, joined) = (*id, *reader, *joined);
    let region = &plan.regions[id];
    let indexed = joined && index.is_some();
    let key = |scope: &Scope| {
        if reader {
            Ok(format!("{v}[0]"))
        } else {
            super::key_expr(plan, region.key, scope)
        }
    };
    if census.literal_regions && arms.iter().all(|(arm, _)| arm.is_none()) {
        return Ok(());
    }
    let value = if scope.flat {
        emit(
            plan,
            census,
            scope,
            id,
            region.kind,
            subject,
            key,
            v,
            index.as_deref(),
            &arms,
            lazy_window.filter(|_| region.kind == RegionKind::Each),
        )?
    } else {
        // The inline formatter needs its temporaries only after every arm returns.
        let inline = || -> super::Checked<String> {
            let arms = arms
                .into_iter()
                .map(|(body, _)| body.unwrap_or_else(|| "[]".into()))
                .collect::<Vec<_>>();
            let key = || key(&scope.with(Some(v.clone()), index.clone(), false));
            Ok(match (region.kind, arms.as_slice()) {
                (RegionKind::When, arms) => {
                    let side = |index: usize| arms.get(index).map_or("[]", String::as_str);
                    match plan.baked_arms().get(&RegionsId(id as u32)) {
                        Some(&branch) => format!("...{}", side(branch)),
                        None => format!("...({subject}?{}:{})", side(0), side(1)),
                    }
                }
                (RegionKind::Each, [a]) => {
                    let (names, values) = if indexed {
                        ("items", "[v,x,...items]")
                    } else if joined {
                        ("items", "[v,...items]")
                    } else {
                        ("", "")
                    };
                    let (open, close) = if joined {
                        (format!("(({names})=>"), format!(")({values})"))
                    } else {
                        (String::new(), String::new())
                    };
                    let param = if index.is_some() {
                        format!("({row})")
                    } else {
                        row.clone()
                    };
                    let key = format!("{param}=>{open}{}{close}", key()?);
                    if scope.qualified_keys {
                        let comma = choose(joined, ",", "");
                        let instance = if multiple_lists(plan) {
                            let extend = census.view_functions.declare(
                                "p,r,k",
                                "return JSON.stringify([...JSON.parse(p||'[]'),[r,k]])",
                            );
                            format!("{extend}(parentKey,{id},key)")
                        } else {
                            format!("JSON.stringify([...JSON.parse(parentKey||'[]'),[{id},key]])")
                        };
                        format!(
                            "...each({subject},{key},({row},key)=>(({names}{comma}parentKey)=>{{const k={instance};return {a}}})({values}{comma}k))"
                        )
                    } else if plan.facts.each_prefix.get() {
                        let prefix = if crate::viewport_list::nested_each(plan, id) {
                            "k+':'".into()
                        } else {
                            format!("'r{id}:'")
                        };
                        format!("...each({prefix},{subject},{key},({row},k)=>{open}{a}{close})")
                    } else {
                        format!("...each({subject},{key},({row},key)=>{open}{{const k='r{id}:'+key;return {a}}}{close})")
                    }
                }
                (RegionKind::Match, [a, b]) if indexed => format!(
                    "...(({v})=>{v}===null?{b}:((items)=>{a})([{v},undefined,...items]))({subject})"
                ),
                (RegionKind::Match, [a, b]) => format!("...(({v})=>{v}===null?{b}:{a})({subject})"),
                _ => return Err("resource region beyond keyed each and option match".into()),
            })
        };
        inline()?
    };
    if region.kind == RegionKind::Each
        && lazy_window.is_none()
        && !crate::viewport_list::retained(plan, id)
    {
        plan.facts.view_each.set(true);
    }
    rows.push((
        region.order,
        crate::viewport_list::region(plan, id, scope, value, census, inputs.clone())?,
    ));
    Ok(())
}
