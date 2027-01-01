//! Stages of the mutation script that read few of the values gathered for it.
use super::*;
use crate::control_emission::{select_template, RowHooks};
use crate::regions::Edit;

/// The names and origins of the sources a mutation can write to.
pub(super) fn mutation_tables(plan: &Plan, js: &mut String) {
    let mut push_list =
        |pre: &str, f: for<'a> fn(&'a Plan<'_>, &exact_plan::FetchesRow) -> &'a str| {
            js.push_str(pre);
            for (i, row) in plan.fetches.iter().enumerate() {
                if i > 0 {
                    js.push(',');
                }
                js.push_str(&quote(f(plan, row)));
            }
        };
    push_list("const sourceNames=[", |p, r| {
        p.str(p.sources[r.source.0 as usize].name)
    });
    push_list("],origins=[", |p, r| p.fetch_place(r));
    js.push_str("];");
}

/// A button can first acquire a press when the window reuses its row.
pub(super) fn press_door(dom: &mut String, row_hooks: &RowHooks, retire: bool) -> Checked<()> {
    let shared_door = row_hooks.text_input && row_hooks.control_dispatch == Some(true);
    if shared_door {
        dom.patch(
            "r.contains(node)&&node._press?controlRun(node,e,node._press):'Dropped'",
            "controlRun(node,e,node._press)",
        )?;
    } else if retire {
        dom.patch(
            "r.contains(node)&&node._press?",
            "r.contains(node)&&!node._retired&&node._press?",
        )?;
    }
    Ok(())
}

/// The row writer's care for split dividers and for nodes that retire.
pub(super) fn retained_rows(
    plan: &Plan,
    dom: &mut String,
    row_hooks: &RowHooks,
    split: bool,
    retire: bool,
) -> Checked<()> {
    if split && crate::routes::split::has_resizable(plan) {
        crate::routes::split::keep_rails(dom, crate::viewport_list::enabled(plan))?;
    }
    press_door(dom, row_hooks, retire)?;
    if retire {
        let anchor = "if(row.text!==undefined){";
        let drop_child = row_hooks.drop_child();
        dom.after(anchor, &format!(
                "if(node.firstElementChild){{for(const child of node.children){{{drop_child}retireEvents(child);}}node.textContent='';node._text=null;node._rows=null;}}"
            ),
        )?;
    }
    Ok(())
}

/// What a development page adds: its own book of writes, and its route checks.
pub(super) fn development(
    plan: &Plan,
    js: &mut String,
    development: bool,
    local: bool,
    read_only: bool,
    routed: bool,
) {
    if development {
        js.push_if(local, "const work=[],cancelled=[],capabilities=[],deliveries=[],book=new Map(),wake=null,complete=()=>'UnknownCapability',land=()=>verdict='Accepted',schedule=()=>{};let sample=()=>performance.now();");
        js.push_str(&crate::routes::select_template(
            include_str!("mutation-dev.js"),
            "writes",
            !read_only,
        ));
    }
    if routed && development {
        js.push_str(&crate::routes::development(plan));
    }
    if routed && crate::routes::joined(plan) && development {
        if let Some(detail) = plan
            .resources
            .iter()
            .position(|r| plan.type_(r.ty).kind == TypeKind::Record)
        {
            js.push_str(&format!("const routeFrame=r.routeCheck.frame;r.routeCheck.frame=()=>({{...routeFrame(),detail:resources[{detail}].value}});"));
        }
    }
}

/// What adoption does for each row whose node the document already holds.
pub(super) fn adopted_row(
    plan: &Plan,
    page: &Page,
    census: &Census,
    js: &mut String,
    controls: &crate::control::Hooks,
    adoption_inputs: &crate::viewport_list::Adoption,
    (shaped, offsets, focus, development): (bool, bool, bool, bool),
) -> String {
    let mut adopt_site = page.cold.bind_action(plan, shaped);
    adopt_site.push_if(
        adoption_inputs.window,
        if census.list_windows.marks {
            "if(row.windowPitch!==undefined&&node.firstElementChild)windowAdopt({rail:row.windowBefore?node.children[1]:node.firstElementChild,slots:node._bakedSlots=new Map()},row.children);"
        } else {
            "if(row.windowPitch!==undefined&&node.firstElementChild)windowAdopt({rail:node.firstElementChild,slots:node._bakedSlots=new Map()},row.children);"
        },
    );
    if !controls.ordinary && controls.activates_early() {
        crate::control::admission::writer();
        adopt_site.push_str("if(row.control)controlRow(node,row,false,true);");
    } else if !controls.ordinary && controls.adopt_discrete {
        crate::control::admission::writer();
        adopt_site.push_str("if(row.control===1)controlRow(node,row);");
    }
    if offsets {
        js.push_str(&crate::projection::props::scroll_offsets(plan));
        let page = crate::page_scroll::selected(plan);
        adopt_site.push_str(choose(
            page,
            "if(row.offsets)scrollOffsets(node,row.attrs,true);",
            crate::projection::props::PLACE_OFFSETS,
        ));
    }
    adopt_site.push_if(focus, "rememberFocusRow(node,row);");
    crate::media::push_adopt_hooks(plan, &mut adopt_site);
    adopt_site.push_str(if census.session_selection {
        concat!(
            "if(node.localName!==row.tag||node.dataset.testid!==row.attrs['data-testid'])hostAdoptionAgrees=false;",
            "if(row.attrs['data-site']!==undefined){",
            "if(hostAdoptionAgrees)node.dataset.site=row.attrs['data-site'];",
            "if(node._hostStyleOwner===undefined)node._hostStyleOwner=hostStyleOwner;}"
        )
    } else if development {
        concat!(
            "if(node.localName!==row.tag||node.dataset.testid!==row.attrs['data-testid'])hostAdoptionAgrees=false;",
            "if(hostAdoptionAgrees){if(row.attrs['data-site']!==undefined)node.dataset.site=row.attrs['data-site'];}"
        )
    } else {
        ""
    });
    adopt_site
}

/// Lets the continuation of a split page listen for submits in place of its first script.
pub(super) fn continued_submit(
    page: &mut Page,
    head: &mut String,
    event_helpers: &mut String,
) -> Checked<()> {
    // Keep the registration separate from the row writer's later transformations.
    const START: &str = "r.addEventListener('submit',";
    const END: &str = "function attachEvent(";
    let (prefix, rest) = event_helpers
        .split_once(START)
        .ok_or("Submit registration")?;
    if rest.contains(START) {
        return Err("Submit registration occurs more than once".into());
    }
    let (listener, functions) = rest.split_once(END).ok_or("Submit registration end")?;
    let registration = format!("{START}{listener}");
    page.region_edits.push(Edit::at(
        head.len(),
        &registration,
        format!("regionListen(r,'submit',{listener}"),
    ));
    head.push_str(&registration);
    *event_helpers = format!("{prefix}{END}{functions}");
    Ok(())
}

/// The state and the doors that a development page offers to the host that drives it.
pub(super) fn host_session(
    plan: &Plan,
    census: &mut Census,
    js: &mut String,
    reached: &[u32],
    (routed, reply_cause): (bool, bool),
) -> Checked<Option<std::ops::Range<usize>>> {
    use std::fmt::Write;
    let esc = |s: &str| crate::sanitize::escape_inline_script(s);
    let res_names: Vec<_> = plan.resources.iter().map(|r| plan.str(r.name)).collect();
    let mut_names: Vec<_> = plan.mutations.iter().map(|m| plan.str(m.name)).collect();
    let held: Vec<_> = reached
        .iter()
        .map(|id| plan.str(plan.slots[*id as usize].name))
        .collect();
    let state_schema = exact_plan_observe::state_schema(plan)?;
    let targets = esc(&serde_json::to_string(&(&res_names, &mut_names)).unwrap());
    let state_schema = esc(&serde_json::to_string(&state_schema).unwrap());
    let slots_js = esc(&serde_json::to_string(&held).unwrap());
    let _ = write!(
        js,
        "const hostSlots={slots_js},hostTargets={targets},hostStateSchema={state_schema};"
    );
    if plan.facts.test_hooks {
        js.push_str(&crate::test_hooks::runtime(plan, reached)?);
    }
    let inline = js.len();
    host::push_host_style_schema(plan, js);
    js.push_str(if routed {
        "const hostURL=()=>routeTop()[2];function hostOpen(raw){let url;try{url=routeURL(raw,true).url;}catch(error){return {Err:error};}const result=turn(()=>{nav=routeMove(hostApplied?'go':'open',nav,url);});if(result==='CommitRefused')throw turn.error;return {Ok:url};}"
    } else {
        "const hostURL=()=>'/';function hostOpen(raw){if(raw!=='/')return {Err:{reason:'UnknownRoute',detail:raw,fix:'This app declares no routes; open /'}};if(!hostApplied&&turn(()=>{})==='CommitRefused')throw turn.error;return {Ok:'/'};}"
    });
    js.push_str(&select_template(
        &host_runtime(plan, census, reply_cause)?,
        "shaped",
        crate::shapes::shared(plan),
    ));
    // All documents share the inspector, even when the first reaches only the router.
    let stateful = plan.slots.len() > usize::from(plan.router.is_some())
        || !plan.resources.is_empty()
        || !plan.mutations.is_empty();
    let edit_tables = host::install_inspector(census, js, inline, stateful);
    js.push_if(routed, "r.routeCheck.open=raw=>{const result=hostOpen(raw);if(result.Err)throw result.Err;return verdict;};");
    Ok(edit_tables)
}
