//! The browser boundary of LLP 1283.000 D4. The plan table alone links it.
use crate::{events::Template, plan::Plan, resource::quote};
use std::fmt::Write;
type Checked<T> = Result<T, String>;

const DEFAULTS: &[(&str, &str)] = &[
    ("/*kept.enter*/", ""),
    ("/*kept.rollback*/", ""),
    ("/*kept.leave*/", ""),
    ("/*kept.write*/", ""),
    ("/*kept.send*/", ""),
    ("/*kept.release*/", ""),
    ("/*kept.sync*/", ""),
    ("/*kept.pending*/", ""),
    ("/*kept.decode*/", ""),
    ("/*kept.reply-open*/", "turn("),
    ("/*kept.reply-close*/", ")"),
    ("/*kept.reply-result*/", ""),
    ("/*kept.reply-recover*/", ""),
    ("/*kept.handler*/", "turn("),
    ("/*kept.value-handler*/", "turn("),
    ("/*kept.failure-handler*/", "turn("),
];

pub(crate) fn plain(source: &str) -> String {
    DEFAULTS
        .iter()
        .fold(source.to_owned(), |text, (mark, value)| {
            text.replace(mark, value)
        })
}

pub(crate) fn select(plan: &Plan, source: &str) -> String {
    if plan.has_kept_mutations() {
        source.to_owned()
    } else {
        plain(source)
    }
}

pub(crate) fn writes(plan: &Plan, head: &mut String) -> Checked<()> {
    if plan.has_kept_mutations() {
        head.patch(
            "/*kept.apply-write*/",
            "if(keptMutationWrite(i,v,a))return;",
        )?;
    } else {
        *head = head.replace("/*kept.apply-write*/", "");
    }
    Ok(())
}

pub(crate) fn wire(plan: &Plan, reached: &[u32], mut runtime: String) -> Checked<String> {
    if !plan.has_kept_mutations() {
        return Ok(runtime);
    }
    let mut rows = String::from("const keptMutationRows={");
    let mut index = String::from("},keptMutationIndex={");
    for row in &plan.kept_mutations {
        let mutation = &plan.mutations[row.mutation.0 as usize];
        let name = quote(plan.str(mutation.name));
        let owner = crate::expr::request_expr(plan, row.owner)?;
        let slot = reached.iter().position(|s| *s == row.operation.0);
        let slot = slot.map_or_else(|| "v=>{}".into(), |i| format!("v=>s{i}=v"));
        let closes = row
            .closes
            .and_then(|source| plan.fetches.iter().position(|f| f.source == source));
        let closes = closes.map_or_else(|| "null".into(), |i| i.to_string());
        write!(rows, "{}:{{name:{name},owner:()=>({owner}),slot:{slot},keep:{},within:{},closes:{closes},queue:{}}},", row.mutation.0, row.keep_ms, row.within_ms, mutation.mode == exact_plan::MutationMode::Queue).unwrap();
        write!(index, "[{name}]:{},", row.mutation.0).unwrap();
    }
    rows.push_str(&index);
    rows.push_str("};const keptMutationOwner=index=>");
    if crate::admission::auth::declared(plan) {
        rows.push_str("accountHold?null:");
    }
    rows.push_str("(keptMutationRows[index].owner()??'');const keptMutationSources=[");
    for (i, fetch) in plan.fetches.iter().enumerate() {
        let request = crate::resource::sources::request(plan, fetch)?;
        let pointer = quote(plan.str(fetch.pointer));
        write!(
            rows,
            "(args,operation)=>({{...({request})(args,operation),pointer:{pointer},source:{i}}}),"
        )
        .unwrap();
    }
    rows.push_str("];");
    for (mark, value) in [
        ("/*kept.enter*/", "const keptMutationMark=keptMutationSteps.length;try{"),
        ("/*kept.rollback*/", "keptMutationSteps.length=keptMutationMark;"),
        ("/*kept.leave*/", "}finally{body.kept?.(verdict,turn.error);}"),
        ("/*kept.release*/", "keptMutationCommit();"),
        ("/*kept.sync*/", "keptMutationProject();"),
        ("/*kept.pending*/", "keptMutationRows[mutations.indexOf(m)]?keptMutationPending(mutations.indexOf(m)):"),
        ("/*kept.decode*/", "if(reply.keptMutation)return reply.keptMutation;"),
        ("/*kept.write*/", "keptMutationEdit(i,v);"),
        ("/*kept.send*/", "if(keptMutationStage(index,source,args))return;"),
        ("/*kept.reply-open*/", "keptMutationHandler(mutations[entry.mutation],"),
        ("/*kept.reply-close*/", ",true)"),
        ("/*kept.reply-result*/", "if(result==='CommitRefused'&&reply.keptMutation)mutations[entry.mutation].active=mutations[entry.mutation].active.filter(e=>e!==entry);"),
        ("/*kept.reply-recover*/", "&&!reply.keptMutation"),
    ] {
        runtime.patch(mark, value)?;
    }
    let handlers = !plan.mutation_failures.is_empty();
    if handlers
        || crate::admission::auth::declared(plan)
        || crate::resource::sources::queued(plan)
        || plan.mutations.iter().any(|m| m.then.is_some())
    {
        runtime.patch("/*kept.handler*/", "keptMutationHandler(m,")?;
    }
    if handlers {
        if (0..plan.mutations.len()).any(|i| plan.receives_replies(i)) {
            runtime.patch("/*kept.value-handler*/", "keptMutationHandler(m,")?;
        }
        runtime.patch("/*kept.failure-handler*/", "keptMutationHandler(m,")?;
    }
    let machine = without_exports(include_str!("kept.js"))?;
    let servers = plan
        .fetches
        .iter()
        .any(|row| plan.fetch_server(row).is_some());
    let select = |js: &str| crate::routes::select_template(js, "servers", servers);
    let adapter = without_exports(&select(include_str!("kept-adapter.js")))?;
    let refreshes = (plan.kept_mutations.iter())
        .any(|row| plan.mutations[row.mutation.0 as usize].refreshes.len > 0);
    let mut bridge =
        crate::routes::select_template(&select(include_str!("kept-page.js")), "refresh", refreshes);
    bridge.patch("/*kept.app*/", &quote(&plan.app_id))?;
    bridge.patch(
        "/*kept.trace*/",
        if plan.facts.development {
            "capabilities.push(capability);"
        } else {
            ""
        },
    )?;
    let signed_in = crate::admission::auth::declared(plan);
    bridge.patch(
        "/*kept.credentials*/",
        if signed_in { "'same-origin'" } else { "'omit'" },
    )?;
    bridge.patch(
        "/*kept.fetch*/",
        if signed_in {
            "accountFetch(accountSend({...request,kept:true}), options)"
        } else {
            "fetch(request.url, options)"
        },
    )?;
    if signed_in {
        bridge.push_str(concat!(
            "document.addEventListener('freeze',()=>{accountPaused=true;clearTimeout(accountRetryTimer);accountRelease();accountClearLeaves();accountFenceTurn();});",
            "document.addEventListener('resume',()=>{accountPaused=false;accountAsk();});"
        ));
    }
    let sdk = "function keptMutationSdk(){\n".to_owned()
        + &machine
        + &adapter
        + "return {KeptAdapter,operationId};}const {KeptAdapter,operationId}=keptMutationSdk();";
    runtime.push_str(&crate::events::compact_script(&format!(
        "{sdk}{rows}{bridge}"
    )));
    Ok(runtime)
}

fn without_exports(source: &str) -> Checked<String> {
    if !source.lines().any(|line| line.starts_with("export ")) {
        return Err("The kept module needs its exports".into());
    }
    Ok(source
        .lines()
        .filter(|line| !line.starts_with("import "))
        .map(|line| line.strip_prefix("export ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n"))
}
