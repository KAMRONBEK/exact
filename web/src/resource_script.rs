use super::*;
use crate::control_emission::choose;
use crate::projection::Page;

pub(crate) const RUNTIME: &str = include_str!("resource.js");

pub(crate) fn runtime(simple_get: bool, dependent: bool, reask: bool) -> String {
    use crate::routes::select_template;
    let source = select_template(RUNTIME, "simple-get", simple_get);
    let source = select_template(&source, "dependent", dependent);
    select_template(&source, "reask", reask)
}

pub(crate) fn script(plan: &Plan, page: &mut Page, census: &mut Census) -> Checked<()> {
    if crate::routes::enabled(plan) || census.development && plan.router.is_some() {
        return crate::routes::script(plan, page, census);
    }
    if !adopts_by_key(plan, census.development) {
        return crate::mutation::script(plan, page, census, census.development, None);
    }
    let emitted_start = census.emitted_handlers;
    let mut js = crate::expr::SCRIPT_START.to_owned();
    let root = crate::embed_build::script_root(census.fragment.as_deref());
    js.push_str(&format!("const r={root};"));
    if census.embed.is_none() {
        js.extend(crate::press_keys::held(plan, false));
    }
    let extended = sources::extended(plan);
    let maximum_start = js.len();
    for (id, index) in slots(plan).iter().enumerate() {
        census.record(format!("slot {index}"), "script");
        let init = sources::initial(plan, *index, census);
        js.push_str(&format!("let s{id}={init};"));
    }
    if let Some(initializers) = sources::root_initializers(plan, census) {
        js.push_str(&initializers);
    }
    if extended {
        js.push_str(&sources::helpers(plan));
    }
    js.push_str("function scalar(v,t){if(typeof v!==t||(t==='number'&&!Number.isFinite(v)))throw Error('shape');return v}function array(v){if(!Array.isArray(v))throw Error('shape');return v}");
    js.push_if(!extended && sources::has_record(plan), "function record(v,f){if(!v||typeof v!=='object'||Array.isArray(v))throw Error('shape');return f.map(([n,d])=>{if(!Object.hasOwn(v,n))throw Error('shape');return d(v[n])})}");
    let fetches = plan
        .resources
        .iter()
        .map(|r| {
            plan.fetch_named(plan.str(r.source))
                .ok_or(sources::UNDECLARED)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let simple_get = fetches.iter().all(|f| {
        plan.str(f.method) == "GET" && plan.str(f.body).is_empty() && !sources::carried(plan, f)
    });
    js.push_str("const resources=[");
    for (id, (r, fetch)) in plan.resources.iter().zip(fetches).enumerate() {
        let initial = sources::resource(plan, r)?;
        if fetch.params.len != r.args.len {
            return Err("resource source argument count".into());
        }
        let request = if sources::carried(plan, fetch) || !plan.str(fetch.body).is_empty() {
            let args = sources::arguments(plan, r)?;
            format!("request:()=>({})([{args}])", sources::request(plan, fetch)?)
        } else {
            let mut url = plan.str(fetch.url).to_string();
            for ((name, _), arg) in plan.fetch_parts(fetch.params).zip(r.args.iter()) {
                let arg = crate::lowering::lower(plan, plan.arg(arg).expr)?;
                let crate::lowering::Expr::Text(value) = arg.value else {
                    return Err("resource request needs constant string arguments".into());
                };
                let encoded = exact_data_seam::fetch_template::encode(&value);
                url = url.replace(&format!("{{{name}}}"), &encoded);
            }
            let url = quote(&url);
            if simple_get {
                format!("url:{url}")
            } else {
                let method = quote(plan.str(fetch.method));
                format!("request:()=>({{method:{method},url:{url},body:'',headers:[]}})")
            }
        };
        let gate = r
            .gate
            .iter()
            .map(|a| expr(plan, plan.arg(a).expr))
            .collect::<Checked<Vec<_>>>()?;
        // An absent gate state is unevaluated; false is the engine's sleeping state.
        let source = optional(extended || !plan.refusals.is_empty(), || {
            format!(
                "source:{},",
                quote(exact_plan::authored_source(plan.str(r.source)))
            )
        });
        js.push_str(&format!("{{{source}value:{initial},pending:false,failed:false,failure:null,gate:{},decode:v=>{},{request}}},",crate::mutation::resource_gate(&gate,&initial),sources::decode_answer(plan,r,&sources::selected(plan,fetch.pointer,"v"),extended.then(|| plan.str(r.name)))?));
        let key = format!("resource {id}");
        if !census.drops(&key) {
            census.record(key, "script");
        }
    }
    let guarded = guarded(plan, None) || crate::expr::dataset::guarded_dataset_resources(plan);
    // A resource gate that can feed itself settles inside a turn, as arithmetic does.
    let dependent = crate::mutation::can_cycle_gates(plan);
    let turned = guarded || dependent;
    js.push_str(if turned {
        "];const k='';const view=()=>"
    } else {
        "];const k='';function render(){patch(r,"
    });
    let view_body = children(plan, None, None, census)?;
    census.emitted_component_defs.clear();
    let view_fns = census.view_functions.take();
    js.push_str(&view_body);
    js.push_str(if turned { ";" } else { ")} " });
    plan.facts.append_actions(&mut js);
    js.push_str(&view_fns);
    let mut template = runtime(simple_get, dependent, turned || sources::can_reask(plan));
    let embedded = census.fragment.is_some() || census.embed.is_some();
    active::keep_focused_row(plan, embedded, &mut template)?;
    if census.fragment.is_some() {
        crate::bindings::index_rows(&mut template, true, false)?;
    }
    let template = request_mount(&template, plan)?;
    let template = crate::head::simple_patch(plan, &template, census)?;
    let mut runtime =
        crate::mutation::guard_gates(plan, each_runtime(plan, &template, false)?, false)?;
    if extended {
        runtime = runtime
            .replace(
                "catch{kind='Shape'}",
                "catch(error){kind='Shape';reply.message=error.message}",
            )
            .replace(
                "reply.message||'',",
                "reply.message?resource.source+': '+reply.message:'',",
            );
    }
    if turned {
        runtime = crate::expr::dataset::guard_resource_turn(plan, &mut js, runtime, guarded)?;
    }
    js.push_str(&page.cold.replay(plan));
    let runtime = runtime.replace(
        "node.onclick=row.press||null;",
        &(page.cold.bind_action(plan, false) + "node.onclick=row.press||null;"),
    );
    let runtime = crate::number_rows::wire(plan, runtime, false)?;
    let mut runtime = crate::active::events::wire(
        plan,
        plan.multiple_handlers(),
        &runtime,
        "node.onclick=row.press||null;",
        page.cold.sent() + crate::preview::attached(plan),
        crate::press_keys::selected(plan),
        !plan.disabled_fieldsets().is_empty(),
        plan.popover_toggles(),
        page.cold.inert,
        props::idref::field::mount(plan),
    )?;
    crate::projection::nodes::specialize(plan, page, census.list_windows.lazy, &mut runtime)?;
    if plan
        .nodes
        .iter()
        .any(|n| !n.handlers.is_empty() && plan.repeated(n.arm))
    {
        js.push_str(&runtime.replace(
            "node.onclick=row.press||null;",
            "node._press=row.press;node._door=e=>r.contains(node)?(node._press(e),'Accepted'):'Dropped';node.onclick=row.press?node._door:null;",
        ));
    } else {
        js.push_str(&runtime);
    }
    if page.cold.actions() {
        js.push_str(choose(turned, "drain(verdict!=='Accepted');", "drain();"));
    }
    js.push_str("})();</script>");
    census.handler_count(plan, census.emitted_handlers - emitted_start)?;
    js.insert_str(
        maximum_start,
        &crate::list_maximum::runtime(plan, false, crate::list_maximum::Carrier::Resource),
    );
    page.activation = crate::expr::script(plan, js, false, false, census, None)?.into();
    Ok(())
}
