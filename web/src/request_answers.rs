//! The reader of the answers that a document rendered for a request carries (LLP 1153.004 §8).
use crate::control_emission::{choose, pick};
use crate::{census::Census, plan::Plan};
use exact_plan::{RenderPolicy, ResourcesId, ResourcesRow};
use std::collections::BTreeSet;

/// Marks the data in the document, and lists the resources that it answers.
pub(crate) const MARK: &str = "data-exact-answers";

/// Whether the app's pages can open from a document with answers. Any other app keeps its script.
pub(crate) fn enabled(plan: &Plan, census: &Census) -> bool {
    let mut routes = plan.routes.iter();
    routes.any(|r| r.render == RenderPolicy::Request)
        && has_data(plan)
        && refusal(plan).is_none()
        && crate::routes::enabled(plan)
        && census.fragment.is_none()
        && census.embed.is_none()
        && !census.development
        && !census.split_regions
}

/// Whether the app has a resource that a server can answer. The browser answers its own sources.
pub(crate) fn has_data(plan: &Plan) -> bool {
    let mut resources = plan.resources.iter();
    resources.any(|row| !crate::resource::sources::platform(plan, row))
}

/// The trusted loader can serve either the bundle of `app.ts` or an entry in `modules/web`.
pub(crate) fn app_read(plan: &Plan, resource: &ResourcesRow) -> bool {
    let module = &plan.facts.app_module;
    let providers = &plan.facts.modules;
    let name = plan.str(resource.source);
    let bundled = providers.bundled_app_ts && !providers.rust_sources.iter().any(|s| s == name);
    crate::app_data::esm::resource(plan, resource)
        && plan.module_named(name).is_none()
        && !module.links_wasm()
        && (!module.has_owned_sources() || bundled)
}

/// Why the client could not start from the answers of this app's resources.
pub(crate) fn refusal(plan: &Plan) -> Option<&'static str> {
    let login = crate::admission::auth::declared(plan);
    login.then_some("Serve the published shell for a login")
}

/// The resources whose failures the app reads, not only that they failed.
pub(crate) fn failure_reads(plan: &Plan) -> BTreeSet<usize> {
    let mut reads = BTreeSet::new();
    plan.each_code(&mut |body| {
        for op in exact_plan::bytecode::instructions(&plan.code_at(body)).flatten() {
            if op.op == exact_plan::Opcode::FailureResource {
                reads.insert(op.args[0] as usize);
            }
        }
    });
    reads
}

/// Refuses the answers of another plan. The server looks for this text in what it publishes.
pub(crate) fn check(digest: &str) -> String {
    format!("sent?.exactPlan!=={}", crate::resource::quote(digest))
}

/// The reader for a page whose runtime is `js`. It runs before the guards, and again after them
/// for what they held. A start that is only `asked` for its views reads too, and starts no wait.
pub(crate) fn reader(plan: &Plan, js: &str, asked: bool, choices: bool) -> String {
    let check = check(&crate::web_keep::plan_digest12(plan));
    let live = crate::live_reads::enabled(plan);
    let shell = plan.facts.route_options.client_shell;
    // The calls of these reads wait in a queue. A list with pages keeps a request instead.
    let queued: Vec<_> = (plan.resources.iter().enumerate())
        .filter(|(id, _)| plan.pagination(ResourcesId(*id as u32)).is_none())
        .filter(|(_, row)| app_read(plan, row))
        .map(|(_, row)| plan.str(row.source))
        .collect();
    let mut sources = queued.iter();
    let app = sources.any(|name| crate::app_data::client::answers_once(plan, name));
    // A module's read has no request. The JSON of its arguments names its answer.
    let (rows, each, read) = if app {
        (
            ["[index,", "]"],
            ".entries()",
            "??((row.appEsm||row.appMember)&&row.pending&&!row.members?{resource:index,request:{url:row.signature??row.lastKey}}:null)",
        )
    } else {
        ([""; 2], "", "")
    };
    // A page of an app read has no request either.
    let mut rows_with_pages = (plan.resource_pages.iter()).map(|page| plan.resource(page.resource));
    let pages = rows_with_pages.any(|row| {
        app_read(plan, row) && crate::app_data::client::answers_once(plan, plan.str(row.source))
    });
    let accepted = format!(
        "{}{}",
        pick(shell, "answered=true;"),
        pick(choices, "if(r._picks)r._picks.answered=true;"),
    );
    crate::events::compact_script(include_str!("request-answers.js"))
        .replace(
            "/*address*/entry.request.url",
            choose(
                pages,
                "entry.request.url??JSON.stringify(entry.request.pageArgs)",
                "entry.request.url",
            ),
        )
        .replace("/*rows*/row", &rows.join("row"))
        .replace("/*each*/", each)
        .replace("/*app*/", read)
        // Each pass over the gates drops the calls of the one before it. The first turn makes those
        // that are still due.
        .replace(
            "/*asks*/",
            pick(
                !queued.is_empty(),
                "$appPending=[];for(const row of resources)if((row.appEsm||row.appMember)&&row.pending)row.lastKey=row.signature=row.previousArgs=null;",
            ),
        )
        .replace("/*plan*/", &check)
        .replace(
            "/*failure*/",
            pick(
                !failure_reads(plan).is_empty(),
                "if(reply.code){answer.failure[0]=reply.code;answer.failure[2]=reply.reason;}",
            ),
        )
        .replace("/*gates*/", crate::resource::sources::gate_call(js))
        .replace(
            "/*pages*/",
            pick(
                !plan.resource_pages.is_empty(),
                "if(row.pageLimit){pageAnswer(row,entry,answer);continue;}",
            ),
        )
        // The answer starts the wait of a live read, as a fetched one does.
        // A client shell adopts no markup of another address.
        .replace("/*asked*/", pick(asked, "asked"))
        .replace("/*shell*/", pick(shell, "let answered=false;"))
        .replace("/*answered*/", &accepted)
        .replace(
            "/*feeds*/",
            pick(live, choose(asked, "if(!asked)feedAsks();", "feedAsks();")),
        )
        .replace(
            "decodeReply(entry,reply)",
            choose(live, "feedAnswer(entry,reply)", "decodeReply(entry,reply)"),
        )
        .replace(
            "row.value=answer.value;",
            choose(
                js.contains("function keptPersist("),
                "{row.value=answer.value;keptPersist(id,entry.request,reply);}",
                "row.value=answer.value;",
            ),
        )
        .replace(
            "/*guards*/",
            // A guard waits until its source has answered, which only a turn would note.
            pick(
                crate::resource::sources::guards_wait(plan),
                "routeSettled.add(id);",
            ),
        )
        .replace(
            "/*settled*/",
            pick(js.contains("function $settled("), "$settled();"),
        )
}

pub(crate) const READ: &str = "readAnswers();";
