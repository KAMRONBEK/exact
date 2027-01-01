//! A scalar region has no structural dependency on a write it can make.
use super::*;
use exact_kernel_style::PropId;
use exact_plan::{BindingKind, EventKind, NodesId, SlotsId};

fn reads_frame(op: &exact_plan::bytecode::Instruction) -> bool {
    matches!(
        op.op,
        Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound | Opcode::LoadParam
    )
}

#[derive(Debug)]
pub(super) enum Activation {
    Static,
    /// The navigation listeners can be the only input, with no scalar writes.
    Scalar(String),
    Dynamic,
}

pub(super) fn script(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    has_timers: bool,
    emitted: Option<&BTreeMap<NodesId, SiteKey>>,
    literal_build: bool,
    presses: bool,
) -> Result<Activation, String> {
    if has_timers || crate::page_scroll::offset(plan) {
        return Ok(Activation::Dynamic);
    }
    let mut handlers = vec![];
    let mut written = BTreeSet::new();
    let visible = runner.visible_views(|_, _| false);
    let shown = || {
        let sites = visible.iter().map(|&view| runner.view_site(view).unwrap());
        sites
            .flat_map(|site| crate::plan::bindings(plan, &plan.node(site)).map(|b| b.expr))
            .chain(active::placement(plan))
    };
    // The small script cannot change the language.
    if crate::texts::translated(plan, shown()) {
        return Ok(Activation::Dynamic);
    }
    // The small script does not follow the fragment.
    if super::reads_entry_fragment(plan, super::node_codes(plan, true, &BTreeSet::new())) {
        return Ok(Activation::Dynamic);
    }
    let unique = |site| {
        emitted.is_none_or(|sites| {
            matches!(sites.get(&site), Some(SiteKey::Bare | SiteKey::Qualified))
        })
    };
    let selector = |site: NodesId| match emitted.and_then(|sites| sites.get(&site)) {
        Some(SiteKey::Qualified) => format!(r#"[data-k^="n{}["]"#, site.0),
        _ => format!(r#"[data-k="n{}"]"#, site.0),
    };
    for &view in &visible {
        let site = runner.view_site(view).ok_or("region site")?;
        let node = plan.node(site);
        if crate::list_window::unfinished(plan, runner, view, true)
            || projection::nodes::unread_control(plan, site.0 as usize, &node)
        {
            return Ok(Activation::Dynamic);
        }
        for id in node.handlers.iter() {
            let h = plan.handler(id);
            if h.event == EventKind::Navigate
                || crate::snapshot::navigation(
                    plan,
                    site,
                    runner
                        .view_node(view)
                        .unwrap()
                        .props
                        .str(PropId::Href)
                        .is_some(),
                )
            {
                continue;
            }
            if h.event != EventKind::Press || h.args.len != 0 || !unique(site) {
                return Ok(Activation::Dynamic);
            }
            let action = plan.action(h.action);
            let ops = active::walk(plan, vec![action.body]);
            let params = |ops: &[exact_plan::bytecode::Instruction]| {
                ops.iter().filter(|op| op.op == Opcode::LoadParam).count()
            };
            // Each action that this one calls gets its parameters from the call.
            let mut passed = 0;
            for id in plan.action_targets(vec![h.action]) {
                if id != h.action {
                    let body = crate::plan::decode(plan, plan.action(id).body);
                    passed += params(&body.map_err(|e| format!("{e:?}"))?);
                }
            }
            if params(&ops) > passed
                || ops.iter().any(|op| {
                    op.op == Opcode::Command || op.op != Opcode::LoadParam && reads_frame(op)
                })
            {
                return Ok(Activation::Dynamic);
            }
            written.extend(active::access(plan, action.body, Opcode::StoreSlot));
            handlers.push((site, action));
        }
    }
    let reads_url = |code| crate::url_inputs::reads(plan, code, false).is_some();
    let passed = || {
        let uses = plan.component_uses.iter();
        uses.filter(|site| crate::regions::included(plan, site.parent, site.arm))
            .flat_map(|site| site.args.iter())
            .map(|arg| plan.arg(arg).expr)
    };
    if handlers.is_empty() {
        if plan.query_params.is_empty() && shown().chain(passed()).any(reads_url) {
            return Ok(Activation::Dynamic);
        }
        if redirects(plan) {
            return Ok(Activation::Dynamic);
        }
        if crate::routes::split::modal_input(plan, runner, &visible) {
            return Ok(Activation::Scalar(crate::control_emission::optional(
                literal_build,
                || super::literal::opening(plan),
            )));
        }
        return Ok(Activation::Static);
    }
    // The text of a component reads the value that it gets, not the state behind it, so this
    // script would not write it.
    if passed().any(|code| {
        reads_url(code) || !active::access(plan, code, Opcode::LoadSlot).is_disjoint(&written)
    }) {
        return Ok(Activation::Dynamic);
    }
    if plan.derives.iter().any(|derive| {
        derive.owner.is_none()
            && !derive.unsettled
            && !active::access(plan, derive.body, Opcode::LoadSlot).is_disjoint(&written)
            && crate::derive::scalar_may_refuse(
                plan,
                derive.body,
                handlers.iter().map(|(_, action)| action.body),
            )
    }) {
        return Ok(Activation::Dynamic);
    }
    // Only a structural dependency on a local write needs the DOM transaction.
    if active::placement(plan).any(|code| {
        !active::access(plan, code, Opcode::LoadSlot).is_disjoint(&written) || reads_url(code)
    }) {
        return Ok(Activation::Dynamic);
    }
    let mut bindings = vec![];
    let mut reached = written.clone();
    for (_, action) in &handlers {
        reached.extend(active::access(plan, action.body, Opcode::LoadSlot));
    }
    for &view in &visible {
        let site = runner.view_site(view).unwrap();
        for b in crate::plan::bindings(plan, &plan.node(site)) {
            let reads = active::access(plan, b.expr, Opcode::LoadSlot);
            if reads.is_disjoint(&written) {
                continue;
            }
            // The scalar script has no live frame for this binding.
            if b.kind != BindingKind::Prop
                || b.id != PropId::Text as u16
                || !unique(site)
                || plan.any_instruction(vec![b.expr], reads_frame)
            {
                return Ok(Activation::Dynamic);
            }
            reached.extend(reads);
            bindings.push((site, b.expr));
        }
    }
    let router = plan.router.map(|slot| slot.0);
    let language = crate::texts::writes(plan).filter(|_| crate::texts::loads(plan));
    if router
        .into_iter()
        .chain(language)
        .any(|slot| reached.contains(&slot))
    {
        return Ok(Activation::Dynamic);
    }
    let mut scope = crate::expr::Scope::default();
    scope.turns = literal_build;
    scope.ordered = literal_build;
    let mut js = String::new();
    // A scalar route can only change text. Its buttons can still move on resize.
    if handlers.len() > 1 {
        js.extend(crate::press_keys::split(plan));
    }
    let mut urls = Vec::new();
    for view in visible {
        let site = runner.view_site(view).unwrap();
        for binding in crate::plan::bindings(plan, &plan.node(site)) {
            if crate::url_inputs::reads(plan, binding.expr, false).is_none() {
                continue;
            }
            if binding.kind != BindingKind::Prop || binding.id != PropId::Href as u16 {
                return Ok(Activation::Dynamic);
            }
            let ops = active::walk(plan, vec![binding.expr]);
            if !unique(site)
                || ops.iter().any(|op| crate::expr::can_refuse(plan, op))
                || super::uses_router_value(plan, &ops)
                || ops.iter().any(|op| {
                    reads_frame(op)
                        || op.op == Opcode::LoadSlot
                            && Some(SlotsId(op.args[0] as u32)) != plan.router
                })
            {
                return Ok(Activation::Dynamic);
            }
            let Ok(value) = crate::expr::lower(plan, binding.expr, &scope) else {
                return Ok(Activation::Dynamic);
            };
            if crate::routes::fragment_link(plan, binding.expr) {
                plan.facts.fragment_href.set(true);
            }
            let (attributes, away) = crate::routes::link(plan, binding.expr, &value);
            urls.push((site, value, away.then_some(attributes)));
        }
    }
    let encodes = (literal_build || !urls.is_empty()) && crate::routes::prelude_encodes(plan);
    if literal_build {
        js.push_str(&super::literal::opening(plan));
    }
    if !urls.is_empty() {
        let fragment = super::cold::fragment(plan);
        if literal_build {
            js.push_str(&format!("const d=coldAddress,routeTop=()=>[0,d.row.name,d.url,'',paramNames.map(n=>d.params[n]||''),{fragment}];"));
        } else {
            js.push_str(&crate::routes::prelude(plan, true, false));
            js.push_str(&format!("let d;try{{d=routeURL(location.pathname+location.search,true);}}catch(refusal){{r.textContent=JSON.stringify(refusal);return;}}const routeTop=()=>[0,d.row.name,d.url,'',paramNames.map(n=>d.params[n]||''),{fragment}];"));
        }
        js.push_str(&crate::routes::href_helper(plan)?);
        for (site, value, away) in urls {
            let key = selector(site);
            if let Some(link) = away {
                js.push_str(&format!(r#"for(const [k,v]of Object.entries({{{link}}}))r.querySelector('{key}').setAttribute(k,v);"#));
                continue;
            }
            if !plan.facts.route_options.external_paths.is_empty() {
                js.push_str(&format!(r#"{{const a=r.querySelector('{key}'),s={value};a.setAttribute('href',routeHref(s));a.dataset.exactLocal=+(s!==a.getAttribute('href'));}}"#));
                continue;
            }
            js.push_str(&format!(
                "r.querySelector('{key}').setAttribute('href',routeHref({value}));"
            ));
        }
    }

    let mut locals = vec![];
    for id in reached {
        let i = resource::slots(plan)
            .binary_search(&id)
            .map_err(|_| "region slot")?;
        let init = resource::sources::initial(plan, id, &mut Census::default());
        js.push_str(&format!(
            "let s{i}={init};Object.defineProperty(regionState.slots,{i},{{get:()=>s{i}}});"
        ));
        locals.push((i, id));
    }
    for (site, _) in &bindings {
        js.push_str(&format!(
            "const n{}=r.querySelector('{}');",
            site.0,
            selector(*site)
        ));
    }
    if let [(i, _)] = locals.as_slice() {
        if scope.turns || resource::transactional(plan) {
            js.push_str(&format!(
                "let nextSlot;const write=(_,v)=>{{nextSlot=v;}};function turn(body){{const saved=s{i};nextSlot=saved;try{{body();if(nextSlot!==saved){{s{i}=nextSlot;render();}}return 'Accepted';}}catch(error){{s{i}=saved;turn.error=error;return 'CommitRefused';}}}}"
            ));
        } else {
            js.push_str(&format!(
                "function turn(body){{const saved=s{i};try{{body();if(s{i}!==saved)render();return 'Accepted';}}catch(error){{s{i}=saved;turn.error=error;return 'CommitRefused';}}}}"
            ));
        }
    } else {
        let values = crate::resource::comma(locals.iter().map(|(i, _)| format!("s{i}")));
        js.push_str(&format!(
            "const read=()=>[{values}],restore=v=>{{[{values}]=v}};"
        ));
        js.push_str("let edits=[];const write=(i,v)=>edits.push([i,v]);function turn(body){const saved=read();edits=[];try{body();for(const [i,v]of edits){switch(i){");
        for (i, _) in &locals {
            js.push_str(&format!("case {i}:s{i}=v;break;"));
        }
        js.push_str("}}if(read().some((v,i)=>v!==saved[i]))render();return 'Accepted';}catch(error){restore(saved);turn.error=error;return 'CommitRefused';}}");
    }
    js.push_str("function render(){");
    for (index, (site, code)) in bindings.iter().enumerate() {
        let value = crate::expr::lower(plan, *code, &scope)
            .map_err(|why| format!("Cannot lower the text binding on node {} ({why})", site.0))?;
        js.push_str(&format!("const v{index}=String({value});"));
    }
    for (index, (site, _)) in bindings.iter().enumerate() {
        js.push_str(&format!("if(!n{}.firstChild)n{}.append(document.createTextNode(''));if(n{}.firstChild.data!==v{index})n{}.firstChild.data=v{index};",site.0,site.0,site.0,site.0));
    }
    js.push('}');
    for (site, action) in handlers {
        let body = crate::expr::lower(plan, action.body, &scope)
            .map_err(|why| format!("Cannot lower action {} ({why})", plan.str(action.name)))?;
        if presses {
            js.push_str(&format!("{{const n=r.querySelector('{}');acts.set(n,n.onclick=e=>{{e.stopPropagation();turn(()=>{{{body}}});}});}}",selector(site)));
            continue;
        }
        js.push_str(&format!(
            "r.querySelector('{}').onclick=e=>{{e.stopPropagation();turn(()=>{{{body}}});}};",
            selector(site)
        ));
    }
    plan.facts.append_actions(&mut js);
    let finite = crate::expr::finite_helper(plan);
    let helpers = plan
        .facts
        .expr_helpers
        .get()
        .definitions(plan, false, false)?;
    let encoder = crate::routes::encoder(plan, encodes);
    let maximum =
        crate::list_maximum::runtime(plan, false, crate::list_maximum::Carrier::ScalarRegion);
    let fns = crate::expr::fns::definitions(plan, &mut js, |_| {});
    Ok(Activation::Scalar(format!(
        "{finite}{helpers}{encoder}{maximum}{fns}{js}"
    )))
}

#[cfg(test)]
#[path = "scalar_region_tests.rs"]
mod tests;
