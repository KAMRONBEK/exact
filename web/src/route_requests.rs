//! The request started by the document is handed to the first accepted turn.
use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
use crate::tx_patch::First;
use crate::{mutation, plan::Plan, regions, resource::quote, resource::sources};
use exact_core_engine::DevStyleSnapshot;
use exact_plan::launch_set::{Launch as Term, LaunchSet};
use exact_plan::{RenderPolicy, TypeKind, Value};
use std::collections::BTreeSet;
use std::fmt::Write;

/// The URL decoder that the launch script shares where a window's identity reads the query.
fn shared_decoder(plan: &Plan) -> &'static str {
    pick(crate::route_window::decodes(plan), "urlDecode,")
}

const RETIRE_LAUNCH: &str = "launch.retire();launch=null;";

pub(crate) fn attach_launch(plan: &Plan, startup: bool) -> String {
    // Adoption pairs the root's children with view rows before the retirement microtask.
    const ATTACH: &str = "const launchScript=r.exactLaunchScript;delete r.exactLaunchScript;let launch=launchScript.exactLaunch;launchScript.remove();";
    let share = format!(
        "const {{{}routeRows,paramNames,routeURL,routePathname,urlEncode,formatters,fetchRequest,requestArgs}}=launch;",
        shared_decoder(plan)
    );
    if startup {
        format!("{ATTACH}{share}")
    } else {
        format!("{ATTACH}{share}launch.attach();queueMicrotask(()=>{{{RETIRE_LAUNCH}}});")
    }
}

#[derive(Default)]
pub(crate) struct Launch {
    pub html: String,
    pub preconnect: String,
    pub sources: BTreeSet<usize>,
    constant: bool,
    pub eager: bool,
    /// Whether the session can move to its own file. A built page keeps it inline, so a saved
    /// copy and a visit that sends no early request still start.
    pub external: bool,
}

/// A constant launch and an adjacent inline turn can share one classic script.
/// The requests still start first. Split activations need their own script boundary,
/// and so does a shell's script, which moves to a file named by its own hash.
pub(crate) fn join_constant_launch(
    page: &mut crate::projection::Page,
    census: &crate::census::Census,
) {
    if !page.request_head.constant
        || page.boot.startup.is_some()
        || page.activation_module
        || census.split_regions
        || census.tx_split
        || census.shell_entry.is_some()
        || census.edit_scripts.is_some()
        || !page.shape_data.is_empty()
    {
        return;
    }
    if let (Some(launch), Some(turn)) = (
        page.request_head.html.strip_suffix("</script>"),
        page.activation.strip_prefix("<script>"),
    ) {
        page.activation = format!("{launch}{turn}").into();
        page.request_head.html.clear();
    }
}

/// Whether a resource may ask at the top route: one whose gate is not false there, a launch
/// row's or a refused resource's, or a refused resource whose gate the set could not read.
/// A gate is decided as the launch script decides it (`decide`).
pub(crate) fn initial_read(plan: &Plan, runner: &DevStyleSnapshot, set: &LaunchSet) -> bool {
    if plan.resources.is_empty() || !super::stateful(plan) {
        return false;
    }
    let Ok(Value::Record(entry)) = regions::top(runner) else {
        return false;
    };
    let Some(name) = entry.get(1).and_then(Value::as_str) else {
        return false;
    };
    let route = (plan.routes.iter()).position(|row| !row.notfound && plan.str(row.name) == name);
    let own = route.map(|route| own_params(plan.route_table(), route));
    let open = |gate: &Term| decide(gate, own.as_deref(), name).1 != Some(Value::Bool(false));
    (set.refused.iter()).any(|(_, _, gate)| gate.as_ref().is_none_or(open))
        || set.rows.iter().any(|row| open(&row.gate))
}

/// The launch script of a document: the launch set's rows, each sent where its gate holds at
/// the URL, and none when it sends no row (LLP 1162.000 D4).
pub(crate) fn document(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    set: &LaunchSet,
    keep_headers: bool,
    answers: bool,
) -> Result<Launch, String> {
    // The paired lab check publishes the same fixture through the ordinary request path.
    #[cfg(debug_assertions)]
    if std::env::var_os("EXACT_ROUTE_REQUESTS_TEST_ORDINARY").is_some_and(|mode| mode == "1") {
        return Ok(Launch::default());
    }
    if plan.resources.is_empty()
        || !super::stateful(plan)
        || !super::enabled(plan)
        || sources::platforms(plan)
    {
        return Ok(Launch::default());
    }
    let Value::Record(entry) = regions::top(runner)? else {
        return Err("The early request needs a route entry".into());
    };
    let name = entry
        .get(1)
        .and_then(Value::as_str)
        .ok_or("The early request needs a route name")?;
    let Some(route) = (plan.routes.iter()).position(|row| entry_matches(plan, row, name)) else {
        return Ok(Launch::default());
    };
    // Guarded destinations suppress protected visit-owned fetches during Hold while
    // allowing R(guard) root auth resources to launch early at cold boot (`LLP 1212.001` D2).
    let mut guarded = None;
    for guard in plan
        .route_guards
        .iter()
        .filter(|g| g.route.0 as usize == route)
    {
        guarded
            .get_or_insert_with(BTreeSet::new)
            .extend(plan.route_guard_resources(guard));
    }
    let own = own_params(plan.route_table(), route);

    let draft = Plan::new(plan);
    let mut calls = String::new();
    let mut sources = BTreeSet::new();
    let mut origins = BTreeSet::new();
    let mut formatters = Vec::new();
    let mut needs_request_helpers = false;
    let mut early = false;
    let mut reads_route = false;
    let mut compares = false;
    // Page zero needs the settled query. Later requests must not overtake it.
    let first_page = plan
        .resource_pages
        .iter()
        .map(|p| p.resource.0 as usize)
        .min();
    for row in &set.rows {
        let (gate, value) = decide(&row.gate, Some(&own), name);
        let prepare = match value {
            Some(Value::Bool(false)) => continue,
            Some(Value::Bool(true)) => None,
            _ => Some(format!("({})?", js(&gate))),
        };
        let index = (plan.resources.iter())
            .position(|r| plan.str(r.name) == row.resource)
            .ok_or("A launch row names a resource")?;
        if first_page.is_some_and(|first| index >= first)
            || guarded
                .as_ref()
                .is_some_and(|allowed| !allowed.contains(&(index as u32)))
        {
            continue;
        }
        let source = sources::fetch_index(plan, &row.source)
            .ok_or("A launch row names a declared source")?;
        let fetch = &plan.fetches[source];
        // A page that never takes the reply would keep its picture.
        if plan.answers_picture(fetch) {
            continue;
        }
        let params = &plan.sources[fetch.source.0 as usize].params;
        let kinds = || {
            params
                .iter()
                .map(|p| plan.type_(plan.source_params[p.0 as usize].ty).kind)
        };
        if plan
            .fetch_parts(fetch.headers)
            .any(|(_, v)| v.contains('{'))
            || !matches!(plan.str(fetch.body), "" | "json" | "graphql")
            || kinds().any(|k| {
                !matches!(
                    k,
                    TypeKind::String
                        | TypeKind::Number
                        | TypeKind::Bool
                        | TypeKind::Record
                        | TypeKind::Option
                )
            })
        {
            return Ok(Launch::default());
        }
        needs_request_helpers |= sources::carried(plan, fetch);
        if origins.len() < 2
            && (row.origin.starts_with("https://") || row.origin.starts_with("http://"))
        {
            origins.insert(row.origin.clone());
        }
        // A declared source's `keep` is a native host's (LLP 1162.000 D2): the page asks as
        // it would without it.
        let selected = plan.resources[index].placeholder.is_none();
        let mut kinds = kinds();
        let args = crate::resource::comma(
            row.args
                .iter()
                .map(|(_, arg)| js_for_kind(arg, kinds.next().unwrap_or(TypeKind::String))),
        );
        let call = if selected {
            format!("start({index},{source},[{args}])")
        } else if plan.facts.development {
            format!("void (work.prepared++,formatters[{source}]([{args}]))")
        } else {
            format!("void formatters[{source}]([{args}])")
        };
        if sources.insert(source) {
            formatters.push(format!("{source}:{}", mutation::request(&draft, fetch)?));
        }
        early |= selected;
        compares |= selected && !row.args.is_empty();
        reads_route |=
            prepare.is_some() || row.args.iter().any(|(_, a)| !matches!(a, Term::Literal(_)));
        match prepare {
            Some(guard) => calls.push_str(&format!("{guard}{call}:null,")),
            None => calls.push_str(&format!("{call},")),
        }
    }
    if !early {
        return Ok(Launch::default());
    }

    let helpers = draft
        .facts
        .expr_helpers
        .get()
        .definitions(&draft, false, false)?;
    let eager = !plan.facts.development && mutation::large_view(plan);
    let boot = launch_template(
        include_str!("route-request-launch.js"),
        plan.facts.development,
        compares,
        eager,
        answers && plan.routes[route].render == RenderPolicy::Request,
    )?
    .replace("/*decode*/", shared_decoder(plan));
    let boot = if boot.contains("/*plan*/") {
        boot.replace("/*plan*/", &quote(&crate::web_keep::plan_digest12(plan)))
    } else {
        boot
    };
    let (dev_cold, caught) = pick(
        plan.facts.development,
        ("||globalThis.exactSessionCold", "work.caught++"),
    );
    // The launch script encodes arguments and shares its encoder, where the route table's URL
    // reading has none.
    let encoder = pick(
        !super::prelude_encodes(plan),
        super::ROUTE_ENCODER.trim_end(),
    );
    let definitions = super::url_prelude(plan) + encoder;
    let options = request_options(
        ",referrer",
        plan.has_timeouts(),
        false,
        plan.facts.development,
    );
    let unsent = (!plan.mutations.is_empty()).then_some(!crate::admission::auth::declared(&draft));
    let send = if eager {
        let kept = plan.facts.kept_pictures.is_some();
        let pictures = [plan.has_pictures(), kept];
        let response = response_body(RESPONSE, true, keep_headers, pictures, unsent)?;
        let response = crate::live_reads::tagged(plan, response);
        format!(
            "{}return {}{response};",
            proof_capture(unsent),
            fetched(kept)
        )
    } else {
        // Observe a rejection until adoption. Unclaimed requests never read the body.
        format!(
            "const reply={};reply.catch(()=>{{}});return reply;",
            fetched(plan.facts.kept_pictures.is_some())
        )
    };
    let transport =
        format!("function fetchRequest(request,controller,forced,referrer){{{options}{send}}}");
    let formatters = formatters.join(",");
    let name = quote(name);
    let top = optional(reads_route, || {
        format!(
            "const top=[,{name},entry.url,,paramNames.map(n=>entry.params[n]||'')],routeTop=()=>top;"
        )
    });
    let helpers = if needs_request_helpers {
        format!("{}{}", helpers, sources::request_helpers_js(plan))
    } else {
        helpers
    };
    let html = format!(
        "<script data-exact-route-requests>(()=>{{{definitions}{helpers}{transport}const formatters={{{formatters}}},requestArgs=Symbol();{boot}if(entry?.row.name!=={name}{dev_cold}||!launchEntry||launchEntry.getState()?.router)return;{top}try{{for(const send of [{calls}])send?.();}}catch{{{caught}}}}})();</script>",
    );
    let preconnect = origins
        .into_iter()
        .map(|origin| {
            format!(
                r#"<link rel="preconnect" href="{}" crossorigin>"#,
                crate::projection::escape(&origin)
            )
        })
        .collect::<String>();
    Ok(Launch {
        html,
        preconnect,
        sources,
        eager,
        external: plan.routes[route].render != RenderPolicy::Build,
        constant: set.rows.iter().all(|row| {
            matches!(row.gate, Term::Literal(_))
                && row
                    .args
                    .iter()
                    .all(|(_, arg)| matches!(arg, Term::Literal(_)))
        }),
    })
}

fn entry_matches(plan: &Plan, row: &exact_plan::RoutesRow, name: &str) -> bool {
    !row.notfound
        && plan.str(row.name) == name
        && (matches!(row.render, RenderPolicy::Request | RenderPolicy::Client)
            || row.render == RenderPolicy::Build && mutation::large_view(plan))
}

/// The places in the route table's parameter record of route `route`'s own path parameters,
/// each named as the router names them (`exact_route::Table::param_names`).
fn own_params(table: &exact_route::Table, route: usize) -> Vec<u16> {
    let names = table.param_names();
    let own = exact_route::Table {
        routes: vec![table.routes[route].clone()],
    };
    (own.param_names().iter())
        .filter_map(|n| names.iter().position(|m| m == n).map(|k| k as u16))
        .collect()
}

/// A gate at a document whose top route is `name`, holding the parameters `own` where it is a
/// route of the table: the gate folded there (`on_route`) and its value (`at`). The launch script
/// and the choice of the startup boundary both decide by it (LLP 1162.000 D4).
fn decide(gate: &Term, own: Option<&[u16]>, name: &str) -> (Term, Option<Value>) {
    let gate = own.map_or_else(|| gate.clone(), |own| on_route(gate, own));
    let value = at(&gate, name, &mut vec![]);
    (gate, value)
}

/// Whether `gate` is true at every address of `route`.
pub(crate) fn holds(plan: &Plan, gate: &Term, route: usize) -> bool {
    let own = own_params(plan.route_table(), route);
    let name = plan.str(plan.routes[route].name);
    decide(gate, Some(&own), name).1 == Some(Value::Bool(true))
}

/// `t` at a URL whose route holds the parameters `own`: each is a nonempty path segment there,
/// so a test of one against "" is false, and the router makes every other parameter "".
fn on_route(t: &Term, own: &[u16]) -> Term {
    let empty = |t: &Term| matches!(t, Term::Literal(v) if v.as_str() == Some(""));
    let fold = |t: &Term| Box::new(on_route(t, own));
    match t {
        Term::Eq(a, b) => match (on_route(a, own), on_route(b, own)) {
            (Term::Param(k), e) | (e, Term::Param(k)) if own.contains(&k) && empty(&e) => {
                Term::Literal(Value::Bool(false))
            }
            (a, b) => Term::Eq(Box::new(a), Box::new(b)),
        },
        Term::Param(k) if !own.contains(k) => Term::Literal(Value::str("")),
        Term::Not(a) => Term::Not(fold(a)),
        Term::If(c, a, b) => Term::If(fold(c), fold(a), fold(b)),
        t => t.clone(),
    }
}

/// `t`'s value at a URL whose top route is `name`, where that decides it; a branch it does not
/// decide holds its condition in each way, as the machine's local does, through its negations.
fn at<'t>(t: &'t Term, name: &str, held: &mut Vec<(&'t Term, bool)>) -> Option<Value> {
    if let Some((_, b)) = held.iter().find(|(c, _)| *c == t) {
        return Some(Value::Bool(*b));
    }
    match t {
        Term::Literal(v) => Some(v.clone()),
        Term::RouteName => Some(Value::str(name)),
        Term::Param(_) | Term::Query(_) | Term::Record(_) | Term::OptSome(_) => None,
        Term::Eq(a, b) => Some(Value::Bool(at(a, name, held)? == at(b, name, held)?)),
        Term::Not(a) => match at(a, name, held)? {
            Value::Bool(b) => Some(Value::Bool(!b)),
            _ => None,
        },
        Term::If(c, a, b) => match at(c, name, held) {
            Some(Value::Bool(c)) => at(if c { a } else { b }, name, held),
            _ => {
                let (mut c, mut way) = (&**c, true);
                while let Term::Not(n) = c {
                    (c, way) = (&**n, !way);
                }
                held.push((c, way));
                let a = at(a, name, held);
                held.last_mut()?.1 = !way;
                let b = at(b, name, held);
                held.pop();
                Some(a?).filter(|a| Some(a) == b.as_ref())
            }
        },
    }
}

/// `t` as script over the launch script's `routeTop()`, spelled as the engine's lowering
/// spells it.
fn js(t: &Term) -> String {
    match t {
        Term::Literal(Value::Number(n)) => exact_plan::bytecode::js_number_expr(*n),
        Term::Literal(Value::Bool(b)) => b.to_string(),
        Term::Literal(v) => quote(v.as_str().unwrap_or_default()),
        Term::RouteName => "routeTop()[1]".into(),
        Term::Param(k) => format!("routeTop()[4][{k}]"),
        Term::Query(q) => super::query_param("routeTop()", &quote(q)),
        Term::Eq(a, b) => format!("({}==={})", js(a), js(b)),
        Term::Not(t) => match &**t {
            Term::Eq(a, b) => format!("({}!=={})", js(a), js(b)),
            t => format!("(!{})", js(t)),
        },
        Term::If(c, a, b) => format!("({}?{}:{})", js(c), js(a), js(b)),
        Term::Record(fields) => format!(
            "[{}]",
            crate::resource::comma(fields.iter().map(|(_, v)| js(v)))
        ),
        Term::OptSome(inner) => js(inner),
    }
}

/// Format a launch term for a declared source parameter kind (`Text`/`Enum`, `SafeUint`/`SafeInt`/`Number`, `Bool`).
fn js_for_kind(t: &Term, kind: TypeKind) -> String {
    match kind {
        TypeKind::Number if !matches!(t, Term::Literal(Value::Number(_))) => {
            format!("Number({})", js(t))
        }
        // Each arm of a choice is a boolean literal or a parameter's text.
        TypeKind::Bool if let Term::If(c, a, b) = t => {
            format!(
                "({}?{}:{})",
                js(c),
                js_for_kind(a, kind),
                js_for_kind(b, kind)
            )
        }
        TypeKind::Bool
            if !matches!(
                t,
                Term::Literal(Value::Bool(_)) | Term::Eq(..) | Term::Not(_)
            ) =>
        {
            format!("({})==='true'", js(t))
        }
        _ => js(t),
    }
}

/// The launch boot, with its development work counts and its comparison of a held request's
/// arguments where a row it sends has any.
fn launch_template(
    template: &str,
    development: bool,
    compares: bool,
    startup: bool,
    answers: bool,
) -> Result<String, String> {
    for (marker, count) in [
        ("/*work{*/", 8),
        ("/*}work*/", 8),
        ("/*args{*/", 2),
        ("/*}args*/", 2),
        ("/*settle{*/", 1),
        ("/*}settle*/", 1),
        ("/*sent{*/", 2),
        ("/*}sent*/", 2),
        ("/*rest{*/", 1),
        ("/*}rest*/", 1),
        ("/*}else{*/", 14),
    ] {
        if template.matches(marker).count() != count {
            return Err(format!("Restore the launch alternatives: {marker}"));
        }
    }
    let template = super::select_template(template, "work", development);
    let template = super::select_template(&template, "sent", answers);
    let template = super::select_template(&template, "rest", answers);
    let template = super::select_template(&template, "settle", startup);
    Ok(super::select_template(&template, "args", compares)
        .lines()
        .map(str::trim)
        .collect())
}

/// Timers and action props can refresh a read without a direct press handler.
pub(crate) fn has_refresh(plan: &Plan) -> bool {
    !plan.resources.is_empty()
        && plan.actions.iter().any(|action| {
            exact_plan::bytecode::instructions(plan.code(action.body))
                .flatten()
                .any(|step| step.op == exact_plan::Opcode::Refresh)
        })
}

/// A scalar route can call its source directly when no host adapter or
/// shared dispatcher intervenes. It can also omit the refresh set when
/// no action refreshes a read.
pub(crate) fn scalar_reads(plan: &Plan) -> bool {
    sources::read_only(plan)
        && plan.resource_pages.is_empty()
        && !sources::keyed(plan)
        && !crate::app_data::esm::enabled(plan)
        && !sources::platforms(plan)
        && !plan.facts.worlds.reads_records()
        && !plan.resources.is_empty()
        && !plan.fetches.is_empty()
        && plan.modules.is_empty()
        && !crate::admission::auth::declared(plan)
        && !plan.resources.iter().any(|row| row.keep)
}

pub(crate) fn refreshable(plan: &Plan) -> bool {
    !scalar_reads(plan)
        || has_refresh(plan)
        || !crate::resource::sources::guard_sources(plan).is_empty()
}

/// Only the scalar resource gates can omit the refresh set. The fallback
/// for a declared source without a resource still clears it on each turn.
pub(crate) fn omit_refresh(mut runtime: String) -> Result<String, String> {
    for site in ["forced=new Set(),", "forced=new Set();", "forced.clear();"] {
        runtime.patch(site, "")?;
    }
    Ok(runtime)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Transport<'a> {
    pub startup: bool,
    pub eager: bool,
    pub development: bool,
    pub after_history: bool,
    pub keyed: bool,
    pub mutations: bool,
    /// Whether the page delivers to writes alone.
    pub bare: bool,
    pub direct: bool,
    pub app_mutations: bool,
    /// A send can write the clipboard, and other copies wait for it.
    pub copies: bool,
    pub misfit: &'static str,
    pub account: bool,
    pub modules: bool,
    /// Whether a mutation takes the outcome of a `share`.
    pub shares: bool,
    /// Whether a mutation checks or replaces a range of a field.
    pub ranges: bool,
    /// Whether a mutation takes the answer to a `requestPermission`.
    pub permissions: bool,
    /// Whether a mutation takes the end of a `loadModel` or an `unloadModel`.
    pub models: bool,
    pub timeouts: bool,
    /// Whether a source answers an `Image`.
    pub pictures: bool,
    /// Whether the page keeps some of them.
    pub kept: bool,
    /// The resources whose reads leave while their view's script loads (`split_reads`).
    pub split_reads: &'a [usize],
}

/// The call that sends a read early, by which the splitter knows a document that has one.
pub(crate) const EARLY_READ: &str = "(e.request,e.controller,e.forced,e.early)";

/// The resources whose reads can leave before their turn commits (LLP 1172.007.001 D4), or none if
/// the page cannot hold them. A method that can write needs a commit first.
pub(crate) fn split_reads(plan: &Plan) -> Vec<usize> {
    // A page with field or guard waits can hold two turns at once (`blur-retry.js`). A `reset`
    // decides which answers may be kept by when they were asked (`web_keep`).
    if plan.facts.route_blur.get()
        || !plan.route_guards.is_empty()
        || plan.facts.route_options.fresh.is_some()
        || crate::admission::auth::declared(plan)
        || plan.facts.replies.enabled()
        || crate::live_reads::enabled(plan)
    {
        return vec![];
    }
    let reads = |row: &exact_plan::ResourcesRow| {
        let fetch = plan.fetch_named(plan.str(row.source))?;
        // A reply that no turn takes would keep its picture.
        if plan.answers_picture(fetch) {
            return None;
        }
        let query = match (plan.str(fetch.method), plan.str(fetch.body)) {
            ("GET", "") => return Some(true),
            ("POST", "graphql") => plan.str(fetch.document).to_owned(),
            ("POST", "json") => {
                let mut names = plan.fetch_parts(fetch.params).map(|(name, _)| name);
                let arg = row
                    .args
                    .iter()
                    .nth(names.position(|name| name == "query")?)?;
                let value = crate::bindings::constant_value(plan, plan.arg(arg).expr)?;
                value.as_str()?.to_owned()
            }
            _ => return None,
        };
        Some(exact_plan::launch_set::is_readonly_graphql_document(&query))
    };
    let rows = plan.resources.iter().enumerate();
    rows.filter_map(|(id, row)| reads(row)?.then_some(id))
        .collect()
}

/// What sends the reads of a turn that waits for a view's script with it, by its hook
/// (LLP 1172.007.001). No read leaves while a write is outstanding. One that a later write could
/// have changed is read again past the browser's cache.
pub(crate) fn split_read_parts(launch: bool, transport: Transport) -> [(&'static str, String); 5] {
    let ids = transport.split_reads;
    if ids.is_empty() {
        return ["find", "send", "early", "take", "forced"].map(|hook| (hook, String::new()));
    }
    let busy = pick(
        transport.mutations,
        "!mutations.some(m=>m.active.length||m.waiting?.length)&&",
    );
    let find = format!(
        "const key=e=>{{const r=resources[e.resource];return JSON.stringify([r?.family??e.resource,r?.key,r?.identity??r?.signature,e.request,!!e.forced]);}},\
         reads=error.regionPending&&resources.map(r=>r.active).filter(e=>{busy}e&&!e.capability&&{ids:?}.includes(resources[e.resource].family??e.resource)).map(e=>[key(e),e]);"
    );
    let hold = include_str!("split-reads.js");
    let hold = super::select_template(hold, "writes", transport.mutations);
    // Documents share the turn and its split views only while its text is the same in each, so what
    // a document can send goes in its own `carry`: without a launch script, nothing leaves early.
    let (entry, read) = if transport.startup {
        ("entry", "entry")
    } else {
        ("e", "capability")
    };
    let send = optional(launch, || format!(" fetchRequest{EARLY_READ}"));
    [
        ("find", find),
        ("send", hold.lines().map(str::trim).collect()),
        (
            "early",
            format!("{{const e={read};if(e.early)return{send};}}"),
        ),
        ("take", format!("??turn.reads?.take({entry})")),
        ("forced", "e.forced||".into()),
    ]
}

/// Places those parts. The splitter drops them where they cannot help (`data_split::split`).
fn wire_split_reads(source: &mut String, launch: bool, transport: Transport) {
    for (hook, part) in split_read_parts(launch, transport) {
        let part = optional(!part.is_empty(), || {
            format!("/*split-reads{{*/{part}/*}}split-reads*/")
        });
        *source = source.replace(&format!("/*split-reads.{hook}*/"), &part);
    }
}

const READ_REQUEST: &str = "const {request}=entry,forced=entry.forced||false;";
const TRACE_REQUEST: &str = "work.push({ticket,forced,method:request.method,url:request.url,body:request.body,headers:request.headers});";
// Claim before yielding so the launch script's retirement preserves the reply.
const LAUNCH_TAKE: &str = "const {request,forced=false}=entry,held=launch?.take(entry.resource,request,forced,routeTop()[2])/*split-reads.take*/;if(held)entry.controller=held.controller;";
const LAUNCH_TAKE_KEYED: &str = "const {request,forced=false}=entry,held=launch?.take(resources[entry.resource]?.family??entry.resource,request,forced,routeTop()[2])/*split-reads.take*/;if(held)entry.controller=held.controller;";

// A visible document can outlive a navigation whose signal never aborts.
const STARTUP_BOUNDARY: &str = concat!(
    "let adoption=true,cold;function startupBoundary(activate){",
    "if(document.hidden||document.prerendering)return;",
    "/*control.entry*/let resume=activate;let timer=setTimeout(open);let held;",
    "const listener=new AbortController(),options={signal:listener.signal,capture:true};",
    "/*control.wake*/function open(event){",
    "if(timer===null||!hidden&&(document.hidden||event?.persisted===false/*control.show*/||event?.isTrusted===false))return;",
    "/*control.wait*/const waiting=activate&&adoption?.aborted===false&&!event?.persisted;",
    "if(waiting&&!held){",
    "held=true;clearTimeout(timer);timer=setTimeout(open,250);",
    "addEventListener('pointerdown',open,options);addEventListener('keydown',open,options);return;",
    "}",
    "clearTimeout(timer);timer=null;listener.abort();",
    "if(hidden)return;",
    "if(!waiting)return resume();",
    // Publish the view while the browser owns the entry.
    "const writers=[stamp,writeRecord];stamp=writeRecord=()=>{};",
    "try{resume();}finally{[stamp,writeRecord]=writers;}}",
    "addEventListener('visibilitychange',open,options);addEventListener('pageshow',open,options);",
    "return activate||new Promise(done=>resume=done);}",
);

const STARTUP_ACCEPTS: &str = concat!(
    "function startupAccepts(entry){if(entry.status!=='Pending')return false;",
    "const row=resources[entry.resource];if(row?.active===entry&&row.enabled)return true;",
    "entry.status='Cancelled';cancelled.push(entry.capability.ticket);entry.controller?.abort();return false;}",
);

const STARTUP_ACCEPTS_RELEASE: &str = concat!(
    "function startupAccepts(entry){if(!book.has(entry.capability))return false;",
    "const row=resources[entry.resource];if(row?.active===entry&&row.enabled)return true;",
    "book.delete(entry.capability);entry.controller?.abort();return false;}",
);

/// What a data runtime prints around its first turn. The runtime is a module, so a person can go
/// Back before it runs. No listener heard that, and the first turn then does what the listener does.
/// It ends before early edits and presses run, which have turns of their own. A person who has
/// focused a control since then keeps it.
pub(crate) const EARLY_TRAVERSAL: (&str, &str) = (
    "const traveled=traversing=!!current().scope&&!!navigation.activation&&navigation.activation.entry?.key!==historyEntry().key;",
    "traversing=false;if(traveled&&verdict==='Accepted'&&document.activeElement===document.body)routeRestore();",
);

/// An address of a pattern that no page has.
pub(crate) fn sample(pattern: &str) -> String {
    let part = |s| match str::starts_with(s, ':') {
        true => "__exact_param",
        false => s,
    };
    let parts: Vec<_> = pattern.split('/').map(part).collect();
    parts.join("/")
}

/// An address of each route.
pub(crate) fn samples<'a>(plan: &'a crate::plan::Plan) -> impl Iterator<Item = String> + 'a {
    let rows = plan.routes.iter().filter(|row| !row.notfound);
    rows.map(|row| sample(plan.str(row.pattern)))
}

/// Only the root URL has matching cold markup in a shared client shell.
/// Other visits go through the keyed patch directly. Positional adoption
/// would give a new pane attributes from unrelated elements of the same tag. A page that a server
/// rendered for a request has the markup of its own address (`answered`).
pub(crate) fn adopt(plan: &crate::plan::Plan, answers: bool) -> String {
    if !plan.facts.route_options.client_shell {
        return "adopt(r,view());".into();
    }
    let own = pick(answers, "answered||");
    let slots = crate::resource::slots(plan);
    // The script holds the router only for a view or an action that reads it.
    let alone = pick(
        plan.router.is_some_and(|nav| slots.contains(&nav.0)),
        "&&nav.stack.length===1",
    );
    format!(
        "if({own}location.pathname==='/'&&!location.search&&!location.hash{alone})adopt(r,view());"
    )
}

/// The fragment of an embedded app's own address, with its `#`. The document around the app has
/// another one.
pub(crate) const OWN_HASH: &str = "(typeof routeHashFull==='function'?routeHashFull().replace(/^[^#]*/,''):new URL(routeMemEntries[routeMemIdx].url).hash)";

/// Ask the guards before a document adopts its published view. The view of a refused page leaves, and
/// the first turn draws the page that the guard names from nothing (`r._refused`), as a visit would.
/// So does the view of a page whose own guard waits for an answer (`waits`), until it is allowed.
/// The fragment of the refused address goes into `next` and not after the new address. While the
/// guard waits, `routePart` holds it, so that it never becomes a part of the visit. An embedded app
/// with a history of its own (`foreign`) leaves the address of the document alone. The document is
/// visible from here on (`GUARDED_HEAD`).
pub(crate) fn guard_opening(foreign: bool, waits: bool, part: bool) -> String {
    let (hash, leave, show) = if foreign {
        (OWN_HASH, "", "")
    } else {
        (
            "location.hash",
            "if(left&&hash)history.replaceState(history.state,'',location.pathname+location.search);",
            "document.documentElement.style.opacity='';",
        )
    };
    let held = pick(
        waits,
        "||routeHolding&&routeGuards.get(top[1])?.some(g=>g[3].length)",
    );
    let keep = pick(part, "if(routeHolding&&!part)routePart=[top,hash];");
    let ask = ask_guards(hash);
    format!("{{{ask}{keep}const left=routeTop()!==top;{leave}if(r._refused=left{held})for(const n of Array.from(r.children))if(n.dataset.k!==undefined)n.remove();{show}}}")
}

/// Asks the guards about the page at the address, whose fragment is `hash`.
fn ask_guards(hash: &str) -> String {
    format!("const top=routeTop(),part=top[5],hash={hash}.slice(1);if(!part)top[5]=hash;routeGuardEnforce();top[5]=part;")
}

/// The start of a split client shell with guards takes a third argument when it is only asked for
/// the views to load (`data_split::GUARDED_START`).
pub(crate) const OPENING: &str = "if(arguments[2])";

/// Answers with the routes that the page will draw, from what the guards say now. A page whose own
/// guard waits for an answer draws none. The start that is asked is dropped, so its router can keep
/// what the guards did to it. The answers of the document can allow the page.
pub(crate) fn opening_views(plan: &crate::plan::Plan, startup: bool, answers: bool) -> String {
    let ask = ask_guards("location.hash");
    let visits = if crate::regions::every_tab(plan) {
        "nav.tabs.flatMap(t=>t[1])"
    } else if crate::regions::draws_stack(plan) {
        "nav.stack"
    } else {
        "[routeTop()]"
    };
    let (waits, allowed) = if crate::resource::sources::guards_wait(plan) {
        (
            "const waits=e=>routeHolding&&routeGuards.get(e[1])?.some(g=>g[3].length);if(waits(top))return[];",
            ".filter(e=>!waits(e))",
        )
    } else {
        ("", "")
    };
    let open = pick(startup, "if(routeOpen())return[];");
    let read = pick(answers, "readAnswers(true);");
    format!("{OPENING}{{{open}{read}{ask}{waits}return {visits}{allowed}.map(e=>e[1]);}}turn.listen();routeAfBc=routeAfOpenBc();")
}

macro_rules! hides {
    ($end:literal) => {
        concat!("{const s=document.documentElement.style;s.opacity=0;addEventListener('load',async()=>{await document.body.exactStart;setTimeout(()=>s.opacity='')})}", $end, "</script>")
    };
}

/// Keeps a guarded page out of sight until its guard is asked. It keeps its layout, for the scroll
/// position and `autofocus`. After a failed start the page shows when nothing of it is left to run:
/// after the window's `load` event, the modules of a split document (`exactStart`) and the timer of
/// `startupBoundary`.
pub(crate) const GUARDED_HEAD: &str = concat!("<script>", hides!(""));

/// `GUARDED_HEAD` of a page that a server renders for a request. The server has asked the guard for
/// the address that it writes into `data-exact-at`, so the page shows there at once. Only the
/// attribute differs from the published page, whose policy then allows the script.
pub(crate) const GUARDED_REQUEST_HEAD: &str = concat!(
    "<script>if(document.currentScript.dataset.exactAt!==location.pathname+location.search)",
    hides!("")
);
/// The scripts that can keep a document out of sight.
pub(crate) const GUARDED_HEADS: [&str; 3] =
    [GUARDED_HEAD, GUARDED_REQUEST_HEAD, GUARDED_SHELL_HEAD];

/// `GUARDED_REQUEST_HEAD` of a client shell whose root page has no guard. The published document
/// has no address and shows at once.
pub(crate) const GUARDED_SHELL_HEAD: &str = concat!(
    "<script>{const at=document.currentScript.dataset.exactAt;if(at!=null&&at!==location.pathname+location.search)",
    hides!("}")
);

/// The adoption of a published view, which a refused page has lost (`guard_opening`).
pub(crate) fn unless_refused(adoption: &str, development: bool) -> String {
    let served = if development {
        "if(r._refused)hostAdoptionAgrees=false;else"
    } else {
        "if(!r._refused)"
    };
    format!("{served}{{{adoption}}}")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn startup_activation(
    js: &mut String,
    adoption: &str,
    launch: bool,
    development: bool,
    scroll: bool,
    restore_controls: bool,
    cold_press: bool,
    forget: &str,
    data_module: bool,
    guards: &str,
    first: Option<&First>,
    replay_locals: bool,
    controls: &crate::control::Hooks,
    (before, after): (&str, &str),
    tools: &str,
) -> usize {
    let cold_patch = first.is_some();
    let (entry, show, wake, wait) = if restore_controls && !controls.ordinary {
        crate::control::admission::writer();
        (
            "const back=activate&&performance.getEntriesByType('navigation')[0]?.type==='back_forward'&&performance.now()+250;let ready;",
            "&&!back",
            concat!(
                "if(back&&document.readyState!=='complete'){",
                "const parsed=()=>setTimeout(()=>setTimeout(()=>{ready=true;if(timer===null)controlSnapshot();else if(!controlRestored)open()}));",
                "if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',parsed,{once:true});else parsed();}",
            ),
            concat!(
                "if(back&&!hidden&&!controlRestored){const left=back-performance.now();",
                "if(left>0&&!ready&&document.readyState!=='complete'){",
                "clearTimeout(timer);timer=setTimeout(open,left);return;}captureControls();}",
            ),
        )
    } else {
        ("", "", "", "")
    };
    js.push_str(
        &STARTUP_BOUNDARY
            .replace("/*control.entry*/", entry)
            .replace("/*control.show*/", show)
            .replace("/*control.wake*/", wake)
            .replace("/*control.wait*/", wait),
    );
    js.push_if(scroll, "let startupScroll;");
    // Back can leave the address that the markup shows before the page starts.
    js.push_if(
        first.is_some_and(First::reopens),
        "const shown=routeAddress();",
    );
    js.push_str("function activate(){");
    // Run adoption and replay together, even when startup waits for a navigation.
    js.push_if(
        data_module,
        "/*split-start{*/if(r._boot?.start)return r._boot.start(activate);/*}split-start*/",
    );
    js.push_str("try{if(routeOpen())return;");
    js.push_str(guards);
    js.push_if(scroll, "startupScroll=startupScroll?.();");
    // The first patch writes the published values over what the browser restored.
    js.push_if(
        restore_controls && controls.ordinary,
        "if(adoption)controlSnapshot();",
    );
    // The browser owns links until the view has been prepared. The cold patch
    // prepares it inside the first turn, which can still refuse.
    if !cold_patch {
        js.push_str(adoption);
        js.push_str("adoption=undefined;");
    }
    let early = controls.activates_early() || controls.picks || cold_press;
    if early && development {
        js.push_str("if(globalThis.exactSessionCold){");
        controls.finish_adoption(js, cold_press, "true");
        js.push_str("return;}");
    } else if development {
        js.push_str("if(globalThis.exactSessionCold)return;");
    }
    js.push_str("cold=startupBoundary();");
    js.push_str(before);
    if let Some(first) = first {
        if !first.begin(js, "routeAddress()!==shown||", controls) {
            let (_, cold) = crate::tx_opt::cold_values(first.guards);
            if let Some(adopt) = first.apart(js) {
                let _ = write!(js, "{adopt}}}else coldPatch={cold};try{{");
            } else {
                let _ = write!(js, "coldPatch={cold};try{{");
            }
        }
    }
    let replay = pick(replay_locals, "replaying=!!publishedLocals;");
    // The cold patch takes the markup as it is. What a kept press changes must be written.
    let written = pick(cold_patch && early, "coldPatch=false;");
    if controls.ordinary || !early {
        if after.is_empty() {
            js.push_str("if(turn(()=>{})==='CommitRefused')throw turn.error;");
        } else {
            js.push_str("const refused=turn(()=>{})==='CommitRefused';");
            js.push_str(after);
            js.push_str("if(refused)throw turn.error;");
        }
        js.push_if(cold_patch, "adoption=undefined;");
        js.push_str(replay);
        js.push_str(written);
        if early {
            controls.finish_adoption(js, cold_press, "verdict!=='Accepted'");
        }
        js.push_if(restore_controls, "if(controlRestored)controlSnapshot();");
    } else {
        crate::control::admission::writer();
        js.push_str("const refused=turn(()=>{})==='CommitRefused';");
        js.push_str(after);
        js.push_if(cold_patch, "if(!refused)adoption=undefined;");
        js.push_if(
            restore_controls,
            "if(!refused&&controlRestored)controlSnapshot();",
        );
        js.push_str(replay);
        js.push_str(written);
        controls.finish_adoption(js, cold_press, "refused");
        js.push_str("if(refused)throw turn.error;");
    }
    js.push_if(cold_patch, "}finally{coldPatch=false;}");
    js.push_str("}finally{cold=null;");
    js.push_if(replay_locals, "replaying=false;publishedLocals=null;");
    js.push_if(scroll, "startupScroll=undefined;");
    js.push_if(restore_controls, "controlRestored=undefined;");
    // A start that failed delivers nothing.
    js.push_str(forget);
    js.push_if(launch, RETIRE_LAUNCH);
    js.push('}');
    js.push_str(tools);
    js.push_str("}if(");
    js.push_if(development, "globalThis.exactSessionCold||");
    let call = js.len();
    js.push_str("!startupBoundary(activate))activate();");
    // The recorder goes on until then.
    js.push_if(!forget.is_empty(), "else r._late=1;");
    if scroll {
        js.push_str(concat!(
            "if(adoption){const x=scrollX,y=scrollY,nodes=Array.from(routeScrollers(),n=>[n,n.scrollLeft,n.scrollTop]);",
            "startupScroll=()=>x!==scrollX||y!==scrollY||nodes.some(([n,left,top])=>n.scrollLeft!==left||n.scrollTop!==top);}",
        ));
    }
    let suffix = js.len() - call;
    js.push_str("})();</script>");
    suffix
}

fn startup_carrier(sender: &str, launch: bool, transport: Transport) -> String {
    // A replacement keeps the entry's key: `take` adopts only at the URL the launch read.
    let take = choose(transport.keyed, LAUNCH_TAKE_KEYED, LAUNCH_TAKE);
    let claim = optional(launch, || format!("launch?.attach();{take}"));
    let held = if launch { ",held" } else { "" };
    let mutation = pick(transport.mutations, "||entry.mutation!==undefined");
    let accepts = if transport.development {
        STARTUP_ACCEPTS
    } else {
        STARTUP_ACCEPTS_RELEASE
    };
    format!(
        "{accepts}{sender}function carry(entry){{/*split-reads.early*/{claim}\
         if(!cold{mutation})return sendRequest(entry,undefined{held});\
         const referrer=location.href;cold.then(()=>{{if(!startupAccepts(entry))return;\
         try{{sendRequest(entry,referrer{held});}}catch(error){{complete(entry.capability,{{kind:'Network',message:error.message}});}}}});}}"
    )
}

pub(crate) fn wire_transport(
    source: &str,
    launch: bool,
    transport: Transport,
    normalized: bool,
    keep_headers: bool,
) -> Result<String, String> {
    let factory = if transport.app_mutations && transport.account {
        "typeof source==='string'?accountSend({appSource:source,args,gen:accountGen}):sources[source](args)"
    } else if transport.app_mutations {
        "typeof source==='string'?{appSource:source,args}:sources[source](args)"
    } else {
        "sources[source](args)"
    };
    let module_factory;
    let factory = if transport.modules {
        module_factory = format!("Array.isArray(source)?{{module:source,args}}:{factory}");
        &module_factory
    } else {
        factory
    };
    let share_factory;
    let factory = if transport.shares {
        let request = if transport.account {
            "accountSend({share:args,gen:accountGen})"
        } else {
            "{share:args}"
        };
        share_factory = format!("source==='{}'?{request}:{factory}", exact_plan::SHARE_SEND);
        &share_factory
    } else {
        factory
    };
    let range_factory;
    let factory = if transport.ranges {
        let source = exact_plan::COMMIT_TEXT_RANGE;
        range_factory = format!("source==='{source}'?{{range:args}}:{factory}");
        &range_factory
    } else {
        factory
    };
    let permission_factory;
    let factory = if transport.permissions {
        let source = exact_plan::PERMISSION_SEND;
        let request = if transport.account {
            "accountSend({permission:args,gen:accountGen})"
        } else {
            "{permission:args}"
        };
        permission_factory = format!("source==='{source}'?{request}:{factory}");
        &permission_factory
    } else {
        factory
    };
    let model_factory;
    let factory = if transport.models {
        let [load, unload] = [exact_plan::LOAD_MODEL_SEND, exact_plan::UNLOAD_MODEL_SEND];
        let request = if transport.account {
            "accountSend({model:source,args,gen:accountGen})"
        } else {
            "{model:source,args}"
        };
        model_factory = format!("source==='{load}'||source==='{unload}'?{request}:{factory}");
        &model_factory
    } else {
        factory
    };
    let prepare = if launch {
        format!("const requestFor=(source,args)=>{{const request={factory};if(launch)request[requestArgs]=args;return request;}};")
    } else if transport.direct {
        String::new()
    } else {
        format!("const requestFor=(source,args)=>{factory};")
    };
    // Authenticated sends may wait for a lock or a worker.
    let unsent = transport.mutations.then_some(!transport.account);
    let normalized = launch || normalized || transport.pictures;
    // Only a deferred boot needs to wake on settlement before adoption.
    let mut response = if transport.eager {
        String::new()
    } else {
        response_body(
            RESPONSE,
            normalized,
            keep_headers,
            [transport.pictures, transport.kept],
            unsent,
        )?
    };
    let before = pick(!transport.eager, proof_capture(unsent));
    let settle = if transport.pictures {
        "settlePicture"
    } else {
        "complete"
    };
    response.push_if(
        normalized,
        &format!(".then(reply=>{settle}(capability,reply))"),
    );
    let carrier = if transport.startup {
        let sender = if launch {
            format!("function sendRequest(entry,referrer,held){{const {{capability,request,forced=false}}=entry;{before}(held?.reply??fetchRequest(request,entry.controller=new AbortController(),forced,referrer)){response};}}")
        } else {
            let options = request_options(
                ",referrer",
                transport.timeouts,
                transport.bare,
                transport.development,
            );
            format!("function sendRequest(entry,referrer){{const {{capability,request,forced=false}}=entry,controller=entry.controller=new AbortController();{options}{before}{}{response};}}", fetched(transport.kept))
        };
        startup_carrier(&sender, launch, transport)
    } else {
        let send = if launch {
            let target = if transport.keyed {
                "resources[e.resource]?.family??e.resource"
            } else {
                "e.resource"
            };
            format!("const e=book.get(capability),held=launch?.take({target},request,forced,routeTop()[2])/*split-reads.take*/;if(held)e.controller=held.controller;(held?held.reply:fetchRequest(request,controller,/*split-reads.forced*/forced))")
        } else {
            let options = request_options(
                "",
                transport.timeouts,
                transport.bare,
                transport.development,
            );
            format!("{options}{}", fetched(transport.kept))
        };
        format!("function carry(capability,request,controller,forced){{/*split-reads.early*/{before}{send}{response};}}")
    };
    let grant = if transport.startup {
        ";book.set(capability,Object.assign(entry,{capability,status:'Pending'}));"
    } else {
        ",controller=new AbortController();Object.assign(entry,{capability,controller,status:'Pending'});book.set(capability,entry);"
    };
    let trace = pick(transport.development, TRACE_REQUEST);
    let send = match (transport.startup, transport.development) {
        (true, false) => "carry(entry);".into(),
        (true, true) => format!("{READ_REQUEST}{trace}carry(entry);"),
        (false, _) => {
            format!("{READ_REQUEST}{trace}carry(capability,request,controller,forced);")
        }
    };
    // A synchronous dispatch error must settle like a rejected fetch after history commits.
    let send = if transport.after_history {
        format!("try{{{send}}}catch(error){{queueMicrotask(()=>complete(capability,{{kind:'Network',message:error?.message}}));}}")
    } else {
        send
    };
    let decode = if !transport.mutations {
        "const row=resources[entry.resource],{source,origin}=row;"
    } else if transport.bare {
        "const row=mutations[entry.mutation],source=sourceNames[entry.source],origin=origins[entry.source];"
    } else {
        "const row=entry.mutation===undefined?resources[entry.resource]:mutations[entry.mutation],source=entry.mutation===undefined?row.source:sourceNames[entry.source],origin=entry.mutation===undefined?row.origin:origins[entry.source];"
    };
    let (send, decode) = if transport.app_mutations {
        (format!("if(entry.request.appSource!==undefined){{appMutationStart(entry);continue;}}{send}"),
         format!("if(entry.request.appSource!==undefined)return appMutationReply(entry,reply);{decode}"))
    } else {
        (send, decode.to_owned())
    };
    let send = if transport.modules {
        format!("if(entry.request.module){{moduleStart(entry);continue;}}{send}")
    } else {
        send
    };
    let decode = if transport.modules {
        format!("if(entry.request.module&&reply.code)return {{failure:[reply.code,reply.message,'']}};{decode}")
    } else {
        decode
    };
    let (send, decode) = if transport.shares {
        (format!("if(entry.request.share){{shareStart(entry);continue;}}{send}"),
         format!("if(entry.request.share)return reply.kind?{{failure:['refused','share: '+reply.message,'']}}:{{value:reply.value}};{decode}"))
    } else {
        (send, decode)
    };
    let (send, decode) = if transport.ranges {
        (format!("if(entry.request.range){{rangeStart(entry);continue;}}{send}"),
         format!("if(entry.request.range)return reply.kind?{{failure:['refused','commitTextRange: '+reply.message,'']}}:{{value:reply.value}};{decode}"))
    } else {
        (send, decode)
    };
    let (send, decode) = if transport.permissions {
        (format!("if(entry.request.permission){{permissionStart(entry);continue;}}{send}"),
         format!("if(entry.request.permission)return reply.kind?{{failure:['refused','requestPermission: '+reply.message,'']}}:{{value:reply.value}};{decode}"))
    } else {
        (send, decode)
    };
    let (send, decode) = if transport.models {
        (format!("if(entry.request.model){{modelStart(entry);continue;}}{send}"),
         format!("if(entry.request.model)return reply.kind?{{failure:['refused',reply.message,'']}}:{{value:reply.value}};{decode}"))
    } else {
        (send, decode)
    };
    let mut carrier = carrier + "\n";
    if transport.app_mutations {
        let mut app = include_str!("app-mutation.js").to_owned();
        // Rollback can restore an active entry after its login has ended.
        app.patch("/*misfit*/", transport.misfit)?;
        app.patch(
            "/*login.current*/",
            pick(transport.account, "entry.request.gen === accountGen && "),
        )?;
        app.patch(
            "/*login.complete*/",
            pick(transport.account, "if (entry.request.gen === accountGen) "),
        )?;
        crate::commands::place_sent_copies(&mut app, transport.copies)?;
        carrier.push_str(&app);
    }
    let (direct, deferred, retirement) = if transport.startup {
        ("", carrier.as_str(), "entry.controller?.abort();")
    } else {
        (carrier.as_str(), "", "entry.controller.abort();")
    };
    let mut source = source.to_owned();
    source.patch_all(&[
        ("/*request.factory*/", prepare.as_str()),
        ("/*request.transport*/", direct),
        ("/*request.startup*/", deferred),
        ("/*request.grant*/", grant),
        ("/*request.send*/", &send),
        ("/*request.decode*/", decode.as_str()),
        ("/*request.limit*/", pick(transport.timeouts, OWN_LIMIT)),
    ])?;
    const RETIRE: &str = "entry.controller/*request.retire*/.abort();";
    if source.matches(RETIRE).count() != 2 {
        return Err("Restore both request retirement hooks".into());
    }
    wire_split_reads(&mut source, launch, transport);
    Ok(source.replace(RETIRE, retirement))
}

const RESPONSE: &str = include_str!("request-transport.js");

/// Abort a request at its source's limit (LLP 1162.002). A timer this late found the page
/// stopped, so the reply gets a second to arrive.
const TIME_LIMIT: &str = concat!(
    "if(request.timeout){const at=Date.now()+request.timeout,",
    "end=()=>controller.abort(new DOMException('the request took too long','TimeoutError'));",
    "setTimeout(()=>Date.now()-at>100?setTimeout(end,1000):end(),request.timeout);}",
);

/// WebKit's `fetch` rejects with an `AbortError`, whatever the reason of the abort.
const OWN_LIMIT: &str = "const why=entry.controller?.signal.reason;if(reply.kind==='Refused'&&why?.name==='TimeoutError')Object.assign(reply,{kind:'Timeout',message:why.message});";

fn request_options(referrer: &str, timeouts: bool, bare: bool, development: bool) -> String {
    let limit = pick(timeouts, TIME_LIMIT).replacen(
        "setTimeout",
        crate::admission::clock::deadline(development),
        1,
    );
    let cache = pick(
        !bare,
        "if(request.method==='GET')options.cache=forced?'reload':'default';",
    );
    format!("{limit}const options={{method:request.method,headers:request.headers,body:request.body||undefined,signal:controller.signal,redirect:'error',credentials:'omit'{referrer}}};{cache}")
}

fn proof_capture(unsent: Option<bool>) -> &'static str {
    match unsent {
        Some(true) => "let u=navigator.onLine===false;",
        Some(false) => "let u=false;",
        None => "",
    }
}

/// The call that sends a request. A page that keeps pictures looks for a kept one first.
fn fetched(kept: bool) -> &'static str {
    if kept {
        "(request.ask?.(options)??fetch(request.url,options))"
    } else {
        "fetch(request.url,options)"
    }
}

/// `pictures` says whether a source answers one, and whether the page keeps any.
fn response_body(
    template: &str,
    normalized: bool,
    keep_headers: bool,
    [pictures, kept]: [bool; 2],
    unsent: Option<bool>,
) -> Result<String, String> {
    for (marker, count) in [
        ("/*reply{*/", 4),
        ("/*}reply*/", 4),
        ("/*keep-headers{*/", 1),
        ("/*}keep-headers*/", 1),
        ("/*picture{*/", 1),
        ("/*}picture*/", 1),
        ("/*}else{*/", 6),
    ] {
        if template.matches(marker).count() != count {
            return Err(format!(
                "Restore the transport reply alternatives: {marker}"
            ));
        }
    }
    let body = super::select_template(template.trim_end(), "keep-headers", keep_headers);
    let body = super::select_template(&body, "picture", pictures);
    let mut body = super::select_template(&body, "reply", !normalized);
    // Booleans hold the pre-fetch proof; zero records received headers.
    body.patch("/*request.received*/", pick(unsent.is_some(), "u=0;"))?;
    if kept {
        crate::kept_pictures::carry(&mut body)?;
    }
    if unsent == Some(true) {
        body = body.replace("'Network'", "u&&'Unsent'||'Network'");
    }
    if unsent.is_some() {
        body = body.replace(
            "kind:error.kind||",
            "kind:u===0&&error.kind==='Unsent'?'Network':error.kind||",
        );
    }
    Ok(body)
}

#[cfg(test)]
#[path = "route_requests_tests.rs"]
mod tests;
