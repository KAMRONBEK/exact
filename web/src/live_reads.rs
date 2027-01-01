//! Reads over `live` sources ask again on their own (LLP 1016.004).
use crate::{control_emission::pick, events::Template, plan::Plan, resource::sources};

/// Whether a resource over this source asks again on its own.
pub(crate) fn live(plan: &exact_plan::Plan, source: &str) -> bool {
    (plan.fetch_named(source)).is_some_and(|fetch| plan.is_live(fetch.source))
}

fn reads(plan: &Plan) -> Vec<usize> {
    let rows = plan.resources.iter().enumerate();
    rows.filter(|(_, row)| live(plan, plan.str(row.source)))
        .map(|(index, _)| index)
        .collect()
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    plan.has_live_sources() && !reads(plan).is_empty()
}

/// Keep the tag of a reply, without its `W/`, for the ask that follows it (RFC 9110 13.1.2).
pub(crate) fn tagged(plan: &Plan, transport: String) -> String {
    const TAGGED: &str =
        "{status:response.status,etag:response.headers.get('etag')?.replace(/^W\\//,''),";
    if !enabled(plan) {
        return transport;
    }
    transport.replace("{status:response.status,", TAGGED)
}

pub(crate) fn wire(plan: &Plan, mut runtime: String) -> Result<String, String> {
    if !enabled(plan) {
        return Ok(runtime);
    }
    runtime = tagged(plan, runtime);
    runtime.after("const wanted=[", "...feedAsks(),")?;
    const UNCHANGED: &str = "if(!answer)return verdict='Accepted';";
    const REFUSED: &str = "if(result==='CommitRefused')feedRefused(entry);";
    if crate::admission::auth::declared(plan) {
        runtime.patch(
            "const answer=decodeReply(entry,reply),request=entry.request;",
            &format!("const answer=feedAnswer(entry,reply),request=entry.request;{UNCHANGED}"),
        )?;
        runtime.patch(
            &crate::mutation::kept_template(
                plan,
                "const result=/*kept.reply-open*/apply(answer)/*kept.reply-close*/;",
            ),
            &crate::mutation::kept_template(
                plan,
                &format!(
                    "const result=/*kept.reply-open*/apply(answer)/*kept.reply-close*/;{REFUSED}"
                ),
            ),
        )?;
    } else {
        runtime.patch(
            &crate::mutation::kept_template(plan, "const result=/*kept.reply-open*/apply(decodeReply(entry,reply))/*kept.reply-close*/;"),
            &crate::mutation::kept_template(plan, &format!(
                "const answer=feedAnswer(entry,reply);{UNCHANGED}const result=/*kept.reply-open*/apply(answer)/*kept.reply-close*/;{REFUSED}"
            )),
        )?;
    }
    let inputs = sources::tracks_inputs(plan);
    let request = if inputs {
        runtime.after(
            "const request=pageRequest(args,row.request);",
            "row.invalid=!!request.refusal;",
        )?;
        "row.request(row.identity)"
    } else if sources::keyed(plan) {
        "row.request(JSON.parse(row.signature))"
    } else {
        "row.request()"
    };
    let writes = !plan.mutations.is_empty();
    let script = crate::routes::select_template(include_str!("live_reads.js"), "writes", writes);
    let script = crate::routes::select_template(&script, "limit", plan.has_timeouts());
    let servers = plan.fetches.iter().any(|f| plan.fetch_server(f).is_some());
    let script = crate::routes::select_template(&script, "servers", servers);
    let script = script
        .replace("/*request*/", request)
        .replace("/*invalid*/", pick(inputs, "row.invalid||"))
        .replace(
            "/*deadline*/",
            crate::admission::clock::deadline(plan.facts.development),
        )
        .replace("/*live*/", &crate::resource::comma(reads(plan)));
    runtime.push_str(&crate::events::compact_script(&script));
    Ok(runtime)
}
