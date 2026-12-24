//! Stages of the mutation script that read few of the values gathered for it.
use super::*;
use crate::control_emission::RowHooks;

/// The names and origins of the sources a mutation can write to.
pub(super) fn mutation_tables(plan: &Plan, js: &mut String) {
    let mut push_list =
        |pre: &str, f: fn(&Plan<'_>, &exact_plan::FetchesRow) -> exact_plan::StrId| {
            js.push_str(pre);
            for (i, row) in plan.fetches.iter().enumerate() {
                if i > 0 {
                    js.push(',');
                }
                js.push_str(&quote(plan.str(f(plan, row))));
            }
        };
    push_list("const sourceNames=[", |p, r| {
        p.sources[r.source.0 as usize].name
    });
    push_list("],origins=[", |_, r| r.origin);
    js.push_str("];");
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
