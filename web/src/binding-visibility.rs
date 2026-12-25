//! What a hidden region keeps, and when a retained visit is on screen.
use super::*;

pub(super) fn visit_visibility(plan: &Plan, site: NodesId, scope: &Scope) -> Option<String> {
    let router = plan.router?;
    if !scope.flat
        || !scope.instances
        || !crate::routes::split::pane(plan, site.0 as usize)
        || crate::routes::split::selected(plan)
        || (!plan.routes.iter().any(|route| route.parent.is_some())
            && !crate::active::writable(plan).contains(&router.0))
    {
        return None;
    }
    let (visit, depth) = members::visit(plan, &plan.node(site), scope)?;
    crate::route_scroll::entry_tabs(plan, visit).flatten()?;
    let outlet = crate::resource::outlet_key(plan)?;
    // The pane and outlet keys must both stringify a visit number.
    use exact_plan::{
        Opcode::{Call, Field, LoadSlot, Return},
        Stdlib,
    };
    let ops = crate::plan::guard_ops(plan, outlet)?;
    (ops == [
        (LoadSlot, u64::from(router.0)),
        (Call, Stdlib::Top as u64),
        (Field, 0),
        (Call, Stdlib::ToString as u64),
        (Return, 0),
    ])
    .then_some(())?;
    let item = scope.item(depth, scope.uses_route_frames(plan))?;
    Some(format!("({item}[0]===routeTop()[0])"))
}

pub(crate) fn hidden(
    plan: &Plan,
    id: usize,
    scope: &Scope,
    inert: &str,
    split: bool,
    body: String,
    census: &mut crate::census::Census,
) -> Result<String, String> {
    if !plan.facts.binding_graph.get() || inert.is_empty() {
        return Ok(body);
    }
    plan.facts.covered_regions.set(true);
    census.covered.insert(id);
    let node = plan.node(NodesId(id as u32));
    let (codes, navigation) = codes(plan, Some(NodesId(id as u32)), node.arm);
    let mut deps = inputs(plan, codes, scope)?;
    argument_inputs(plan, id, &mut deps);
    if plan.router.is_some() && navigation {
        deps.push("nav".into());
    }
    let mut shown = if split {
        "shown".to_owned()
    } else {
        let inert = inert
            .strip_prefix(",inert:")
            .ok_or("hidden region needs its declared inert expression")?;
        format!("!({inert})")
    };
    let mut membership = members::Membership {
        visit: members::visit(plan, &node, scope),
        ..Default::default()
    };
    // A detail can be on top while its primary pane still reads live bindings.
    if let Some((_, depth)) = membership.visit.filter(|_| {
        !split && !plan.route_splits.is_empty() && crate::routes::split::active(plan, census)
    }) {
        let item = scope
            .item(depth, scope.uses_route_frames(plan))
            .ok_or("Split visit is outside its stack")?;
        shown.push_str(&format!("||routeSplitVisible({item})"));
    }
    let collect = |membership: &mut members::Membership| {
        members::tree(plan, Some(NodesId(id as u32)), node.arm, scope, membership)
            .map(|(rows, _)| format!("[{}]", rows.join(",")))
    };
    let mut members = (scoped(plan) && plan.router.is_some())
        .then(|| collect(&mut membership))
        .transpose()?;
    if membership.collection {
        plan.facts.member_collection.set(true);
    }
    // A proven arm can depend on an owned slot's version. Unclassified local
    // membership reads keep the whole-view reader.
    let local = |codes| {
        plan.any_instruction(codes, |i| {
            i.op == Opcode::LoadSlot && plan.slots[i.args[0] as usize].owner.is_some()
        })
    };
    let mut all = membership.codes.clone();
    all.extend(membership.arms.values().flatten().copied());
    let print = |inputs| crate::shapes::inputs(plan, scope, inputs);
    let full = print(deps.clone());
    let wide = membership.collection && local(all.clone());
    let partitioned = membership.collection
        && !membership.deeper
        && (membership.arms.len() > 1 || wide && !membership.arms.is_empty())
        && !local(membership.codes.clone());
    let mut flags = ",m";
    let version = if !membership.collection {
        None
    } else if !partitioned && !wide {
        let narrow = version_inputs(plan, all, scope, Version::Membership, false)?.values;
        deps.retain(|dep| !narrow.contains(dep));
        deps.extend(narrow.iter().cloned());
        let narrow = print(narrow);
        let spaced = scope.flat && !crate::viewport_list::enabled(plan);
        let flag = choose(spaced, "m ?", "m?");
        (narrow != full).then(|| format!("{flag}{narrow}:{}", print(deps)))
    } else if partitioned {
        let depth = membership
            .visit
            .ok_or("Partitioned membership needs a visit")?
            .1;
        let item = scope
            .item(depth, scope.uses_route_frames(plan))
            .ok_or("membership visit is outside its shell scope")?;
        let common = version_inputs(
            plan,
            std::mem::take(&mut membership.codes),
            scope,
            Version::Membership,
            false,
        )?
        .values;
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (name, codes) in std::mem::take(&mut membership.arms) {
            let mut inputs = version_inputs(plan, codes, scope, Version::Membership, false)?.values;
            inputs.retain(|dep| common.binary_search(dep).is_err());
            if !inputs.is_empty() {
                groups.entry(inputs).or_default().push(name);
            }
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by(|(_, left), (_, right)| left[0].cmp(&right[0]));
        deps.retain(|dep| common.binary_search(dep).is_err());
        deps.sort_unstable();
        deps.dedup();
        // At most two groups can print their ordered branches directly.
        let compact = groups.len() > 2;
        let pair = |inputs: &[String]| {
            let mut ordered = deps.clone();
            ordered.retain(|dep| inputs.binary_search(dep).is_err());
            let narrow = [inputs, &common].concat();
            ordered.extend(narrow.iter().cloned());
            format!("m?{}:{}", print(narrow), print(ordered))
        };
        let capture = |dep: &String| match deps.binary_search(dep) {
            Ok(i) => format!("t({i})"),
            Err(_) => dep.clone(),
        };
        let mut choices = String::new();
        for (mut inputs, names) in groups {
            let guard = if let [name] = names.as_slice() {
                format!("{item}[1]==={name}")
            } else {
                let table = format!("{{__proto__:null,[{}]:0}}", names.join("]:0,["));
                let selector = census
                    .view_functions
                    .constant(&table, census.member_tables.as_mut());
                format!("{item}[1] in {selector}")
            };
            let branch = if compact {
                // Moving the highest remaining index first keeps the other indices valid.
                inputs.reverse();
                let captured: Vec<_> = inputs.iter().map(capture).collect();
                format!("m?[{}]:[{}]", inputs.join(","), captured.join(","))
            } else {
                pair(&inputs)
            };
            choices.push_str(&format!("{guard}?{branch}:"));
        }
        Some(if compact {
            flags = ",m,w,n,t";
            let reads = deps.join(",");
            let vector = format!(
                "...(w=m?[]:[{reads}],t=m||((i,v=w[i])=>(w[i]=w.at(-1),w.pop(),v)),n={choices}[],w),...n"
            );
            print(std::iter::once(vector).chain(common).collect())
        } else {
            format!("{choices}{}", pair(&[]))
        })
    } else {
        None
    };
    if version.is_some() {
        plan.facts.member_version.set(true);
    }
    if partitioned {
        membership.omit_empty = true;
        members = Some(collect(&mut membership)?);
    }
    let region = if plan.facts.development {
        if scope.flat {
            census.view_functions.retained().into()
        } else {
            let runtime = crate::tokens::retained(false);
            format!("({runtime})")
        }
    } else {
        "region".into()
    };
    Ok(if scope.flat {
        let version = match version {
            Some(version) => census
                .view_functions
                .read_with(plan, scope, flags, &version),
            None => census.view_functions.read(plan, scope, &full),
        };
        let compute = census.view_functions.callback(plan, scope, &body);
        let members = members.map_or_else(
            || "null".into(),
            |body| census.view_functions.read(plan, scope, &body),
        );
        let env = crate::shapes::capture(plan, scope);
        format!("{region}({id},k,{shown},{version},{compute},{members}{env})")
    } else {
        let members = members.map_or_else(String::new, |body| format!(",()=>{body}"));
        let parameter = if flags == ",m" { "m" } else { "(m,w,n,t)" };
        let version = match version {
            Some(expr) => format!("{parameter}=>{expr}"),
            None => format!("()=>{full}"),
        };
        format!("{region}({id},k,{shown},{version},()=>{body}{members})")
    })
}
