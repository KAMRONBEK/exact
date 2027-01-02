//! Pattern documents and their URL projection (LLP 1172.011).
pub(crate) use crate::control_emission::select_template;
use crate::control_emission::{choose, pick, select};
use crate::events::Template;
use crate::resource::sources;
use crate::route_scroll::{client, private_paths, scalar_session, scroll_session};
use crate::{
    active::{events::replace_once, reached, single_visit, visit_row},
    census::Census,
    diagnostic::unsupported,
    plan::Plan,
    projection::{nodes, props, Page},
    resource_heading,
};
use exact_kernel_style::PropId;
use exact_plan::{Opcode, Plan as RawPlan, RenderPolicy, RoutesRow, TypeKind};
use serde_json::json;
use std::collections::BTreeSet;
#[path = "route_codec.rs"]
pub(crate) mod codec;
pub(crate) use codec::{emit_guards, prelude_encodes};
#[path = "route_instances.rs"]
mod route_instances;
pub(crate) use route_instances::{covered, instances};
#[path = "route_kept.rs"]
mod kept;
pub(crate) use kept::build_note as kept_values_note;
pub(crate) use kept::{opening_address, standalone, InstanceSlots};
#[path = "route_fragments.rs"]
mod fragments;
#[path = "route_moves.rs"]
mod moves;
use crate::sanitize::wrap_fragment_href as fragment_href;
pub(crate) use fragments::{fragment_link, unmatched_link};
pub(crate) use moves::{
    back_or_select, declared, moves_links, moves_router, operations, Operations,
};
#[path = "route_requests.rs"]
pub(crate) mod requests;
#[path = "route_slide.rs"]
pub(crate) mod slide;
#[path = "route_split.rs"]
pub(crate) mod split;

pub(crate) const NATIVE_LINK: &str = r#"[target]:not([target=""],[target=_self i]),[download]"#;

pub(crate) fn external(plan: &Plan, raw: &str) -> bool {
    contract_types::routes::external_link(&plan.facts.route_options.external_paths, raw)
}

pub(crate) fn local_target<'a>(plan: &Plan, href: Option<&'a str>) -> Option<&'a str> {
    let raw = href?;
    (raw.starts_with('/') && !raw.starts_with("//") && !external(plan, raw))
        .then(|| raw.split('#').next().unwrap())
}

/// Exact entries are already safe by construction. Prefixes also need
/// to check the rest of the authored path before any URL formatting.
pub(crate) fn external_test(paths: &contract_syntax::ExternalPaths) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut tests = Vec::new();
    if !paths.exact.is_empty() {
        tests.push(format!("{}.includes(p)", json!(paths.exact)));
    }
    if !paths.prefixes.is_empty() {
        tests.push(format!(
            r#"!/[\\%\x00-\x20\x7f]|\/\.\.?(?:\/|$)/.test(p)&&{}.some(x=>p===x||p.startsWith(x+'/'))"#,
            json!(paths.prefixes)
        ));
    }
    Some(format!(
        "(s=>{{const p=s.split(/[?#]/,1)[0];return {}}})",
        tests.join("||")
    ))
}

pub(crate) use exact_plan_analysis::arguments::forward;

pub(crate) fn may_refuse_href(plan: &Plan, code: exact_plan::Code, value: &str) -> bool {
    crate::active::walk(plan, vec![code])
        .iter()
        .any(|op| match op.op {
            // Only the checked lowering throws. Other bindings can import the same helper.
            Opcode::Concat => value.contains("$concat("),
            _ => crate::expr::can_refuse(plan, op),
        })
}

pub(crate) fn guard_href(
    plan: &Plan,
    site: usize,
    code: exact_plan::Code,
    routed: bool,
    attrs: String,
) -> String {
    let report = if plan.facts.development {
        format!("console.warn('Unset href on node {site}',String(e));")
    } else {
        String::new()
    };
    let mut clear = String::from("href:null");
    if routed {
        if opens_unmatched(plan) && unmatched_link(plan, code) {
            clear.push_str(",'data-exact-away':null");
        }
        if !plan.facts.route_options.external_paths.is_empty() {
            clear.push_str(",'data-exact-local':null");
        }
    }
    // Mirror Trap::refused. URL validation and other traps still cancel the turn.
    let refusal =
        "/^(PathParameter:|StringTooLong$|ValueToo(Large|Deep)$|RangeCount$|IterationLimit$)/";
    format!("...(()=>{{try{{return {{{attrs}}}}}catch(e){{if(!{refusal}.test(e.message))throw e;{report}return {{{clear}}}}}}})()")
}

/// The attributes of a link with a computed address, and whether the browser may have to open it.
pub(crate) fn link(plan: &Plan, code: exact_plan::Code, value: &str) -> (String, bool) {
    let away = opens_unmatched(plan) && unmatched_link(plan, code);
    let (helper, marks, href) = if away {
        ("routeLink", "...h", "h.href")
    } else {
        ("routeHref", "href:h", "h")
    };
    let attributes = if plan.facts.route_options.external_paths.is_empty() {
        format!("{}{helper}({value})", if away { "..." } else { "href:" })
    } else {
        format!("...((s,h={helper}(s))=>({{{marks},'data-exact-local':+(s!=={href})}}))({value})")
    };
    (attributes, away)
}

fn external_anchor(plan: &Plan, anchor: &str) -> Option<String> {
    let external = external_test(&plan.facts.route_options.external_paths).map(|test| format!("(a=>a?.origin===location.origin&&a.dataset.exactLocal!=='1'&&{test}(a.getAttribute('href')||''))({anchor})"));
    if !opens_unmatched(plan) {
        return external;
    }
    let away = format!("{anchor}?.dataset.exactAway==='1'");
    Some(external.map_or_else(|| format!("({away})"), |test| format!("({away}||{test})")))
}

/// Whether a link can take an address that no route matches. The app has no `notfound` route to
/// show for it, so `routeLink` marks the link and every listener leaves it to the browser.
pub(crate) fn opens_unmatched(plan: &Plan) -> bool {
    *plan.facts.view.opens_unmatched.get_or_init(|| {
        plan.router.is_some()
            && !plan.routes.iter().any(|route| route.notfound)
            && plan.view_nodes().any(|(_, node)| {
                node.node_type != exact_kernel_style::NodeType::SvgUse as u8
                    && crate::plan::first_prop(plan, &node, PropId::Href)
                        .is_some_and(|href| unmatched_link(plan, href.expr))
            })
    })
}

pub(crate) fn external_guard(plan: &Plan, anchor: &str) -> String {
    external_anchor(plan, anchor).map_or_else(String::new, |test| format!("if({test})return;"))
}

pub(crate) fn plain_link(plan: &Plan) -> String {
    let local = external_anchor(plan, "e.target?.closest?.('a')")
        .map_or(String::new(), |test| format!("&&!{test}"));
    format!("!e.button&&!e.metaKey&&!e.ctrlKey&&!e.shiftKey&&!e.altKey&&e.target?.closest('a[href]:not({NATIVE_LINK})')?.origin===location.origin{local}")
}

pub(crate) fn dev_link_press(plan: &Plan) -> String {
    let guard =
        external_anchor(plan, "e.target?.closest?.('a')").map(|test| format!("if(!{test})"));
    guard.unwrap_or_default() + "e.preventDefault();"
}

pub(crate) fn link_owner(authored: bool) -> &'static str {
    if authored {
        "const owner=a?.closest('[data-route-navigate]')??r.querySelector('[data-route-navigate]');"
    } else {
        "let owner;"
    }
}

pub(crate) fn has_navigate_handler(plan: &Plan) -> bool {
    *plan.facts.view.has_navigate_handler.get_or_init(|| {
        plan.handlers.iter().any(|h| {
            #[cfg(test)]
            crate::census::record_visit(&plan.facts.publication_work.route_handler_visits);
            h.event == exact_plan::EventKind::Navigate
        })
    })
}

pub(crate) fn has_href(plan: &Plan) -> bool {
    *plan.facts.view.has_href.get_or_init(|| {
        plan.bindings.iter().any(|b| {
            #[cfg(test)]
            crate::census::record_visit(&plan.facts.publication_work.route_binding_visits);
            b.kind == exact_plan::BindingKind::Prop && b.id == PropId::Href as u16
        })
    })
}

pub(crate) fn input(plan: &Plan) -> bool {
    plan.router.is_some() && (has_navigate_handler(plan) || has_href(plan))
}
#[path = "route_locations.rs"]
mod locations;
use locations::location_table;
pub(crate) use locations::{location_params, location_rows, CheckedLocations, LocationLookup};

pub(crate) fn address(plan: &Plan, raw: &str) -> Result<String, String> {
    if plan.route_params.is_empty()
        && plan.redirects.is_empty()
        && (plan.facts.route_options.reserve_literals || !plan.routes.iter().any(|r| r.tab))
    {
        location_table(plan, |table| match table.open(raw) {
            Ok(value) => table.url(&value).map_err(|e| e.to_string()),
            Err(error)
                if error.reason == exact_location::Reason::UnknownRoute
                    && plan.routes.iter().any(|r| r.notfound) =>
            {
                table.unmatched_url(raw).map_err(|e| e.to_string())
            }
            Err(error) => Err(error.to_string()),
        })
    } else {
        plan.canonical_address(raw)
    }
}

pub(crate) fn hint_routes(
    plan: &Plan,
    addresses: BTreeSet<String>,
) -> Result<BTreeSet<String>, String> {
    let fallback = plan
        .routes
        .iter()
        .find(|r| r.notfound)
        .map(|r| plan.str(r.name));
    location_table(plan, |table| {
        Ok(table.match_route_names(&addresses, fallback))
    })
}

pub(crate) fn is_scheme_relative(trimmed: &str) -> bool {
    matches!(trimmed.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
}

pub(crate) fn href(plan: &Plan, raw: &str) -> Result<String, String> {
    if external(plan, raw) {
        return Ok(raw.into());
    }
    let (base, fragment) = raw.split_at(raw.find('#').unwrap_or(raw.len()));
    let base = base.trim_matches(' ');
    if is_scheme_relative(base) {
        return Err("Unsafe href".into());
    }
    let base = if base.is_empty()
        || base
            .find([':', '/', '\\', '?'])
            .is_some_and(|c| c > 0 && base.as_bytes()[c] == b':')
    {
        base.to_owned()
    } else if plan.router.is_some() && base.starts_with(['/', '\\']) {
        let (path, query) = base.split_at(base.find('?').unwrap_or(base.len()));
        address(plan, &(path.replace('\\', "/") + query))?
    } else {
        exact_location::url::canonical(base)
    };
    Ok(base + fragment)
}

pub(crate) fn href_helper(plan: &Plan) -> Result<String, String> {
    let mut source = crate::sanitize::route_href_runtime_js(&[]);
    if plan.facts.fragment_href.get() {
        source = fragment_href(&source)?;
    }
    if let Some(guard) = external_return(plan) {
        let start = "function routeHref(r){";
        source.patch(start, &format!("{start}{guard}"))?;
    }
    source.push_if(opens_unmatched(plan), include_str!("route-link.js"));
    Ok(source)
}

pub(crate) fn external_return(plan: &Plan) -> Option<String> {
    external_test(&plan.facts.route_options.external_paths)
        .map(|test| format!(r"if(typeof r==='string'&&!/\p{{Cc}}/u.test(r)&&{test}(r))return r;"))
}

fn navigation_helpers(
    plan: &Plan,
    scroll: bool,
    deferred: bool,
    startup: bool,
    fragments: bool,
    literal_regions: bool,
) -> Result<String, String> {
    let authored = has_navigate_handler(plan);
    let options = &plan.facts.route_options;
    let prepares = deferred && crate::regions::redirects(plan);
    let links = has_href(plan) || options.embedded;
    let returns = authored && options.client_shell && plan.route_guards.is_empty();
    let choices = [
        ("page-fade", options.page_fade),
        ("hover", crate::active::events::hover(plan)),
        ("authored", authored),
        ("startup", startup),
        // A sign-out link can dispatch navigate after click() returns.
        ("sign-out", plan.fetch_named("exactSignOut").is_some()),
        ("fragment", fragments),
        ("raw-hash", fragments || options.stack_hash),
        ("stack-hash", options.stack_hash),
        // Interception commits a new entry before the handler runs. Let an
        // authored return to an ancestor pop its original entry and restore focus.
        ("return", returns && !deferred),
        // The commit places intercepted visits. Leave native fragment targeting
        // to the browser when the session tracks neither fragments nor scrollers.
        ("places", scroll || options.stack_hash),
        ("prepares", prepares),
        // A field edit can finish while the module loads. Only the link's
        // own turn can claim the arrival and release it before dialog focus.
        ("early", !plan.facts.blur_redirects() && !prepares),
        ("literal-region", literal_regions),
        ("tx-split", plan.facts.tx_split),
        ("deferred", deferred),
        // The link's handler runs after the new entry releases a pending Back.
        ("back-link", links && operations(plan).native_pop),
    ];
    let mut js = crate::bindings::hooks(
        select(include_str!("route-links.js"), &choices).trim_end(),
        &[
            // `closest` also reaches a form, which can have a `target` of its own.
            (
                "/*native-link*/",
                &NATIVE_LINK
                    .replace("[target]", "a[target]")
                    .replace("[download]", "a[download]"),
            ),
            ("/*external*/", &external_guard(plan, "a?.closest('a')")),
            ("/*undrawn*/", &crate::regions::skip_undrawn(plan)[0]),
            ("/*owner*/", link_owner(authored)),
        ],
    )?;
    if plan.facts.route_href.get() || (plan.facts.tx_split && has_href(plan)) {
        js = href_helper(plan)? + &js;
    }
    js.push_script(&select(include_str!("route-intercept.js"), &choices));
    js.push_str(choose(
        deferred,
        "\nreturn true;};\nregionListen(navigation,'navigate',event=>{if(!regionLink(event))routeCapture(event);});\n",
        "\n});\n",
    ));
    Ok(js)
}
pub(crate) fn has_pattern_shell(plan: &Plan) -> bool {
    plan.routes.iter().any(|r| {
        plan.str(r.pattern).contains(':') && !crate::static_pages::is_static_pages_route(plan, r)
    })
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    keyed_stack(plan) || enabled_unkeyed(plan)
}

// Each `_unkeyed` form leaves out `keyed_stack`, which asks them and makes every answer true.
pub(crate) fn enabled_unkeyed(plan: &Plan) -> bool {
    plan.router.is_some()
        && (has_navigate_handler(plan)
            || split::modal_session(plan)
            || retained(plan) && client(plan)
            || plan.reads_split()
            || (split::selected(plan) || crate::route_window::enabled(plan))
                && !plan.handlers.is_empty()
            || crate::admission::live(plan)
            || crate::window_mode::repaints(plan)
            || has_pattern_shell(plan)
            || !plan.query_params.is_empty()
            || !plan.route_guards.is_empty()
            || crate::url_inputs::needed(plan)
            || scalar_session(plan)
            || crate::static_pages::is_scalar_session(plan)
            || local_move(plan)
            || one_document(plan))
}
type DocumentResult =
    Result<(Vec<(String, String)>, Vec<u8>, BTreeSet<String>), Box<exact_diag::Diagnostic>>;

fn document_path(url: &str) -> String {
    let file = format!("{}/index.html", url.trim_matches('/'));
    file.trim_start_matches('/').into()
}

/// An address deeper than every route, for the document of the `notfound` route.
pub(crate) fn unmatched_address(plan: &Plan) -> String {
    let depth = |r: &RoutesRow| plan.str(r.pattern).split('/').count();
    let deepest = plan.routes.iter().map(depth).max().unwrap_or_default();
    "/__exact_notfound".repeat(deepest + 1)
}

/// `written`: the compiler wrote the `notfound` route (LLP 1116.009 D2), so
/// the app has no `notfound` line to add `render=build` to yet.
fn notfound_refusal(written: bool) -> Box<exact_diag::Diagnostic> {
    if written {
        return unsupported(
            "The notfound route the compiler adds needs build-time rendering",
            "Add `notfound render=build` to the routes table",
        );
    }
    unsupported(
        "Authored notfound route needs build-time rendering",
        "Declare notfound with render=build and a static view",
    )
}

pub(crate) fn literal_documents(
    plan: &crate::plan::Plan,
    written_notfound: bool,
) -> Result<Vec<(String, String)>, Box<exact_diag::Diagnostic>> {
    if plan.routes.is_empty() {
        return Ok(vec![("/".into(), "index.html".into())]);
    }
    let mut routes = Vec::new();
    for route in &plan.routes {
        let url = plan.str(route.pattern);
        let build = route.render == RenderPolicy::Build && plan.str(route.pages).is_empty();
        if route.notfound {
            if !build {
                return Err(notfound_refusal(written_notfound));
            }
            routes.push((unmatched_address(plan), "404.html".into()));
            continue;
        }
        if crate::static_pages::is_static_pages_route(plan, route) {
            crate::static_pages::push_static_documents(plan, route, &mut routes, None)?;
            continue;
        }
        let segment = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        };
        if !build || !url.starts_with('/') || url != "/" && !url[1..].split('/').all(segment) {
            return Err(unsupported(
                format!("Route {url} needs request-time route enumeration"),
                "Declare a literal path with render=build",
            ));
        }
        routes.push((url.to_string(), document_path(url)));
    }
    Ok(routes)
}

/// The declared redirects, for the server that reads `routes.json`.
pub(crate) fn redirect_rows<'a>(plan: &'a Plan) -> impl Iterator<Item = serde_json::Value> + 'a {
    plan.redirects.iter().filter_map(|rd| {
        let target = plan.routes.get(rd.to_route.0 as usize)?;
        let mut row = json!({
            "pattern": plan.str(rd.from_pattern),
            "redirect": plan.str(target.pattern),
            "status": rd.status,
        });
        let param_map = plan.str(rd.param_map);
        if !param_map.is_empty() {
            row["param_map"] = json!(param_map);
        }
        Some(row)
    })
}

pub(crate) fn documents(plan: &Plan, exact_paths: bool, written_notfound: bool) -> DocumentResult {
    let shell = plan.facts.route_options.client_shell;
    if shell
        && (exact_paths
            || !stateful(plan)
            || !plan.routes.iter().any(|r| plan.str(r.pattern) == "/")
            || (plan.routes.iter()).any(|r| r.render == RenderPolicy::Build))
    {
        return Err(unsupported(
            "Cannot publish a single client shell",
            "Use a stateful router at /, routes that render in the client or for a request, and a pattern-capable host, or remove web_routes.client_shell",
        ));
    }
    let mut documents = vec![];
    let mut rows = vec![];
    let mut shells = BTreeSet::new();
    for (i, r) in plan.routes.iter().enumerate() {
        let pattern = plan.str(r.pattern);
        if crate::static_pages::is_static_pages_route(plan, r) {
            crate::static_pages::push_static_documents(plan, r, &mut documents, Some(&mut rows))?;
            continue;
        }
        if !plan.str(r.pages).is_empty() {
            return Err(crate::static_pages::refuse_external_pages(
                pattern,
                "needs page enumeration",
                "Use a pure compile-time `pages=` expression or one shell document per route pattern",
            ));
        }
        if shell {
            if r.notfound {
                rows.push(json!({"notfound":true,"document":"index.html","status":404}));
            } else {
                rows.push(json!({"pattern":pattern,"document":"index.html"}));
            }
            continue;
        }
        if r.notfound {
            if r.render != RenderPolicy::Build && !joined(plan) {
                return Err(notfound_refusal(written_notfound));
            }
            documents.push((unmatched_address(plan), "404.html".into()));
            continue;
        }
        let parameter = codec::parameterized(pattern);
        if exact_paths && parameter {
            return Err(unsupported(
                format!("Route {pattern} needs a pattern-capable host"),
                "Deploy this publication to a host that reads routes.json",
            ));
        }
        let document = if parameter {
            let file = format!("routes/{i}.html");
            shells.insert(file.clone());
            file
        } else {
            document_path(pattern)
        };
        let sample = requests::sample(pattern);
        if !parameter && pattern != "/" {
            rows.push(crate::static_pages::literal_escape_redirect_row(
                pattern, &document,
            ));
        }
        documents.push((sample, document.clone()));
        rows.push(json!({"pattern":pattern,"document":document}));
    }
    rows.extend(redirect_rows(plan));
    if shell {
        documents.push(("/".into(), "index.html".into()));
        shells.insert("index.html".into());
    }
    Ok((documents, serde_json::to_vec(&rows).unwrap(), shells))
}
pub(crate) fn pane_attr(plan: &Plan, site: usize, covered: &str) -> String {
    if props::has_prop(plan, site, PropId::Inert) {
        format!("'data-route-pane':({covered}?'':'0')")
    } else {
        "'data-route-pane':''".into()
    }
}
pub(crate) fn prelude(plan: &Plan, covered_in_head: bool, split: bool) -> String {
    crate::output::covering_script_if(plan, joined(plan) && !covered_in_head && !split)
        + &url_prelude(plan)
}

#[cfg(test)]
#[path = "../tests/support/route_walk.rs"]
mod route_walk;

pub(crate) fn checks_root(plan: &Plan) -> bool {
    !plan.facts.tx_split && declared(plan).replace && crate::active::reached(plan).unchecked_replace
}

pub(crate) fn url_prelude(plan: &Plan) -> String {
    emit_url_prelude(plan, || {
        // The selected route can change which window commands are reachable.
        let windows = crate::route_window::enabled(plan);
        plan.facts.view.url_prelude[usize::from(windows)]
            .get_or_init(|| {
                #[cfg(test)]
                crate::census::record_visit(&plan.facts.publication_work.codec_builds);
                codec::emit_for_plan(plan)
            })
            .clone()
    })
}

fn emit_url_prelude(_plan: &Plan, write: impl FnOnce() -> String) -> String {
    let source = write();
    #[cfg(test)]
    _plan.facts.publication_work.record_url_write(&source);
    source
}

const ROUTE_ENCODER: &str = include_str!("route-url-encode.js");

pub(crate) fn encoder(plan: &Plan, encodes: bool) -> &'static str {
    let missing = plan.facts.route_encode.get() && !encodes;
    pick(missing, ROUTE_ENCODER.trim_end())
}
/// Whether the document of an embedded app has to show more than one route.
fn one_document(plan: &Plan) -> bool {
    plan.facts.route_options.embedded && plan.routes.len() > 1
}
/// Whether a document's URL can differ from the one the build settled: a pattern with a parameter,
/// the not-found page, a declared query or a location read. Any other stateless document ships no script.
pub(crate) fn varies(plan: &Plan, sample: &str) -> bool {
    stateful(plan)
        || one_document(plan)
        || sample.contains("__exact_")
        || !plan.query_params.is_empty()
        || crate::url_inputs::needed(plan)
}
fn only_router(plan: &Plan) -> bool {
    plan.resources.is_empty()
        && plan.mutations.is_empty()
        && plan.handlers.is_empty()
        && plan.slots.len() == 1
}

// A press on a build-rendered route can move even if it reads no stack.
fn local_move(plan: &Plan) -> bool {
    reached(plan).moves && plan.routes.iter().all(|r| r.render == RenderPolicy::Build)
}

fn moving_stack(plan: &Plan) -> bool {
    reached(plan).moves && (reached(plan).stack || reached(plan).depth) || local_move(plan)
}

pub(crate) fn stateful(plan: &Plan) -> bool {
    keyed_stack(plan) || stateful_unkeyed(plan)
}

pub(crate) fn stateful_unkeyed(plan: &Plan) -> bool {
    session_unkeyed(plan)
        || !plan.route_guards.is_empty()
        || crate::page_scroll::offset(plan)
        || one_document(plan) && !only_router(plan)
        || enabled_unkeyed(plan) && {
            let reads = reached(plan);
            reads.alias_top || only_router(plan) && (reads.stack || reads.tab || reads.record)
        }
        || acts_on_answers(plan)
}

/// Whether the page has an answer and handlers beside it, such as a button that shares or refreshes
/// it. Such a page runs a session even when it writes no state and opens no route.
fn acts_on_answers(plan: &Plan) -> bool {
    plan.router.is_some()
        && plan.mutations.is_empty()
        && !plan.resources.is_empty()
        && !plan.handlers.is_empty()
}

// A stack read can select the session writer for a URL shell. It cannot
// provide navigation for a keyed view that depends on the opening URL.
pub(crate) fn session_state(plan: &Plan) -> bool {
    keyed_stack(plan) || session_unkeyed(plan)
}

fn session_unkeyed(plan: &Plan) -> bool {
    !plan.resource_pages.is_empty()
        || split::modal_session(plan)
        || (input(plan) && enabled_unkeyed(plan) || sources::platforms(plan))
        || scalar_session(plan)
        || crate::static_pages::is_scalar_session(plan)
        || crate::admission::live(plan)
        || joined_unkeyed(plan)
        || crate::drawing::Drawings::any_surface(plan)
        || crate::window_mode::repaints(plan)
        || crate::app_data::esm::enabled(plan)
        || plan.router.is_some() && moving_stack(plan)
        || enabled_unkeyed(plan)
            && (sources::failures(plan).message || reached(plan).stack && reached(plan).depth)
        || (plan.router.is_some()
            && !retained(plan)
            && !plan.resources.is_empty()
            && plan.mutations.is_empty()
            && !plan.query_params.is_empty())
        || (!plan.handlers.is_empty()
            && !plan.resources.is_empty()
            && !plan.mutations.is_empty()
            && plan
                .resources
                .iter()
                .all(|r| matches!(plan.type_(r.ty).kind, TypeKind::Record | TypeKind::List)))
}
pub(crate) fn admit(plan: &Plan) -> Result<(), Box<exact_diag::Diagnostic>> {
    if plan.resource_pages.is_empty()
        && scalar_session(plan)
        && plan.handlers.iter().any(|h| {
            exact_plan::bytecode::instructions(plan.code(plan.action(h.action).body))
                .any(|i| i.is_ok_and(|i| i.op == Opcode::Refresh))
        })
    {
        return Err(unsupported(
            "Unsupported pair: resource refresh + scalar routes. Scalar routed refresh needs transactional action lowering",
            "Use a mutation refresh or add transactional scalar route actions",
        ));
    }
    if !stateful(plan) && !only_router(plan) {
        return Err(unsupported(
            "Routed state needs visit-owned history and retirement lowering",
            "Add an action handler or mark the root route `tab` for multi-screen push stacks",
        ));
    }
    if first_root(plan).is_none() {
        return Err(unsupported(
            "URL shells need a route root",
            "Declare a literal tab root",
        ));
    }
    Ok(())
}
/// The builder gives each node its own handler range. A lone input handler
/// can take its scalar directly from the DOM event wrapper.
pub(crate) fn lowered_inputs(plan: &Plan, development: bool) -> BTreeSet<usize> {
    if development || !expanded(plan) || !plan.mutations.is_empty() {
        return BTreeSet::new();
    }
    let ordinary = crate::control::admission::outside(plan);
    let cold = plan.facts.cold_region.is_some();
    plan.view_nodes()
        .filter(|(site, n)| n.handlers.len == 1 && !crate::modules::is_file_input(plan, *site, n))
        .filter(|(_, n)| ordinary || n.node_type != exact_kernel_style::NodeType::Control as u8)
        .filter(|(_, n)| !cold || crate::regions::included(plan, n.parent, n.arm))
        .map(|(_, n)| n.handlers.start as usize)
        .filter(|&i| plan.handlers[i].event == exact_plan::EventKind::Input)
        .collect()
}
const ROUTE_ANCESTOR: &str = include_str!("route-ancestor.js");
pub(crate) fn script(plan: &Plan, page: &mut Page, census: &mut Census) -> Result<(), String> {
    if !census.development {
        admit(plan).map_err(|d| d.message.clone())?;
    }
    if census.development || stateful(plan) {
        let mut selected = plan.route_selection(census.development);
        selected.facts.route_inputs = lowered_inputs(plan, census.development);
        #[cfg(test)]
        census.observe_routes(&mut selected);
        crate::control::admission::hand(plan, &selected);
        if scalar_session(plan)
            || crate::static_pages::is_scalar_session(plan)
            || requests::has_refresh(plan)
            || reached(plan).moves && (!joined(plan) || crate::active::writes_again(plan))
        {
            selected.facts.transactional.get_or_init(|| true);
        }
        crate::mutation::script(&selected, page, census, census.development, Some(plan))?;
        let (all, route) = (&plan.facts, &selected.facts);
        let functions = route.printed_fns.take();
        all.printed_fns.borrow_mut().extend(functions);
        all.materials.borrow_mut().extend(route.materials.take());
        all.part_rules.borrow_mut().extend(route.part_rules.take());
        page.route_href |= route.route_href.get();
        let mut script = std::sync::Arc::unwrap_or_clone(std::mem::take(&mut page.activation));
        if census.refuses_document() {
            page.shape_data.clear();
            return Ok(());
        }
        let end = "})();</script>";
        // A large app's script has tens of megabytes, so these parts go into it in place.
        if script.ends_with(end) {
            let at = script.len() - end.len();
            let loads = match census.tx_split {
                true => split::BackLoads::Region {
                    router: page.boot.nav.is_some(),
                },
                false => split::BackLoads::Nothing,
            };
            let back = split::back_script(&selected, loads);
            if census.split_regions && plan.facts.cold_region.is_none() {
                let edit = split::continued_back(&selected, census.literal_regions, &back);
                page.region_edits.extend(
                    edit.map(|(back, from, to)| crate::regions::Edit::at(at + back, from, to)),
                );
            }
            if !back.is_empty() {
                page.boot.extend_tail(back.len());
                script.reserve_exact(back.len());
                script.insert_str(at, &back);
            }
        }
        if input(plan) && plan.facts.cold_region.is_none() {
            let body = script
                .strip_suffix(end)
                .ok_or("route script wrapper")?
                .len();
            let scroll = crate::route_scroll::places(plan);
            let links = |deferred: bool| {
                navigation_helpers(
                    &selected,
                    scroll,
                    deferred,
                    !deferred && page.boot.startup.is_some(),
                    census.list_windows.fragments,
                    deferred && census.literal_regions,
                )
            };
            let helpers = if page.boot.nav.is_some() {
                crate::tx_opt::cold_nav_intercept(&selected)?
            } else {
                links(false)?
            };
            if census.split_regions {
                page.region_edits
                    .push(crate::regions::Edit::at(body, &helpers, links(true)?));
            }
            page.boot.links = helpers.len();
            page.boot.extend_tail(helpers.len());
            script.reserve_exact(helpers.len());
            script.insert_str(body, &helpers);
        }
        page.activation = script.into();
        return Ok(());
    }
    let own = census.embed.as_ref().map(|embed| embed.history);
    let hash =
        "addEventListener('hashchange',()=>{nav[5]=location.hash.slice(1);patch(r,view());});";
    let own_location = || ["", "", "", hash].map(String::from);
    let [open, fragment, stamp, follow] = own.map_or_else(own_location, |mode| {
        crate::route_embed::own_address(mode, has_peers(plan))
    });
    let reads_depth = reached(plan).depth;
    let choices = [
        ("own", own.is_none()),
        (
            "reserved",
            reads_depth && plan.facts.route_options.reserve_literals,
        ),
        ("tab-contexts", crate::native_route::page_contexts(plan)),
        ("context-query", codec::declares_queries(plan)),
        ("peers", has_peers(plan)),
        ("depth", reads_depth),
        ("tabs", expanded(plan)),
    ];
    let mut js = crate::expr::SCRIPT_START.to_owned();
    js.push_script(&select(include_str!("route-page.js"), &choices));
    // The prelude holds text that the author wrote, so it comes in last.
    let mut js = js
        .replace("/*route.ancestor*/", ROUTE_ANCESTOR)
        .replace("/*embed.open*/", &open)
        .replace("/*embed.fragment*/", &fragment)
        .replace("/*embed.stamp*/", &stamp)
        .replace(
            "/*prelude*/",
            &prelude(plan, page.covered, split::active(plan, census)),
        );
    let mut regions = plan.regions.iter();
    let repeats = regions.any(|r| r.kind == exact_plan::RegionKind::Each);
    let helper = choose(repeats, "function each(", "function patch(");
    let template = crate::resource::runtime(false, false, true);
    let runtime = &template[template.find(helper).unwrap()..];
    let runtime = runtime.split_once("r.exact=").unwrap().0;
    let mut runtime = runtime.replace("node.onclick=row.press||null;", "");
    // No visit of this page gives an element a tab index.
    if crate::active::takes_focus(plan) {
        let embedded = census.fragment.is_some() || census.embed.is_some();
        crate::active::keep_focused_row(plan, embedded, &mut runtime)?;
    }
    if census.fragment.is_some() {
        // The stylesheet of a fragment stands before its rows and has no key.
        runtime.before("node.remove();", "if(node.localName!=='style')")?;
    }
    let view = crate::resource::children(plan, None, None, census)?;
    let runtime = crate::head::simple_patch(plan, &runtime, census)?;
    census.emitted_component_defs.clear();
    let mut runtime = crate::resource::each_runtime(plan, &runtime, false)?;
    crate::projection::nodes::specialize(plan, page, census.list_windows.lazy, &mut runtime)?;
    js.push_str(&runtime);
    crate::list_maximum::route_helpers(plan, &mut js);
    if plan.facts.route_href.get() {
        js.push_str(&href_helper(plan)?);
    }
    js.push_str(&crate::route_window::runtime(plan, census, false));
    plan.facts.append_actions(&mut js);
    js.push_str(&census.view_functions.take());
    js.push_str("const view=()=>");
    js.push_str(&view);
    js.push_str(";patch(r,view());");
    js.push_str(&follow);
    js.push_str("})();</script>");
    page.activation =
        crate::expr::script(plan, js, false, prelude_encodes(plan), census, None)?.into();
    Ok(())
}
// Match exact_location::search_param_url, including form encoding and first match.
fn query_param(entry: &str, name: &str) -> String {
    format!("((u,k)=>new URLSearchParams(u.split('#',1)[0].replace(/^[^?]*/,'')).get(k)??'')({entry}[2],{name})")
}

pub(crate) fn call(
    plan: &Plan,
    f: exact_plan::Stdlib,
    args: &[impl AsRef<str>],
) -> Result<String, String> {
    use exact_plan::Stdlib::*;
    let arg = |i: usize| args.get(i).map(AsRef::as_ref).ok_or("route argument");
    let first = arg(0)?;
    Ok(match f {
        EncodeRouteSegment => {
            plan.facts.route_encode.set(true);
            format!("((v)=>{{if(!v||v==='.'||v==='..'||/[\\/\\\\\\0]/.test(v))throw Error('PathParameter: Use a path segment without separators or NUL');return urlEncode(v)}})({first})")
        }
        Stack => format!("{first}.stack"),
        Depth if !plan.facts.development && !stateful(plan) => "visitCount".into(),
        Depth => format!("{first}.stack.length"),
        Top if first == "nav" => "routeTop()".into(),
        Top => format!("{first}.stack.at(-1)"),
        SearchParam => query_param(first, arg(1)?),
        Fragment => format!("{first}[5]"),
        _ => return Err(format!("route {f:?} standard function")),
    })
}

/// Whether the stack can hold two visits. A direct load can bring a parent visit without a move.
pub(crate) fn layered(plan: &Plan) -> bool {
    let parent = stack_parent(plan);
    reached(plan).moves || plan.routes.iter().any(|r| parent(r).is_some())
}

// A page that runs a session draws its whole stack: the pages below a direct address, and those
// that a link covers. Any other page draws its top page alone (`static_pages::draws_top`).
fn keyed_stack(plan: &Plan) -> bool {
    *plan.facts.keyed_stack.get_or_init(|| {
        crate::resource::outlet_key(plan).is_some()
            && (reached(plan).stack || reached(plan).tabs)
            && (reached(plan).can_stack
                || plan.routes.iter().filter(|r| !r.notfound).nth(1).is_some())
            && crate::static_pages::runs(plan)
            && (plan.nodes.iter().any(|n| visit_row(plan, &n).is_some())
                || plan.nodes.iter().any(|n| split::visit_page(plan, &n))
                    && crate::static_pages::keys_match(plan))
    })
}

pub(crate) fn joined(plan: &Plan) -> bool {
    *(plan.facts.joined).get_or_init(|| keyed_stack(plan) || joined_unkeyed(plan))
}

fn joined_unkeyed(plan: &Plan) -> bool {
    if plan.handlers.is_empty() {
        return plan.reads_split();
    }
    let keeps_state = plan.slots.len() > 1 || !plan.mutations.is_empty() || back_or_select(plan);
    retained(plan) && client(plan) && keeps_state
        || split::selected(plan)
        || crate::route_window::enabled(plan)
        || plan.resources.len() == 2
            && plan.mutations.len() == 1
            && [TypeKind::List, TypeKind::Record]
                .into_iter()
                .all(|kind| plan.resources.iter().any(|r| plan.type_(r.ty).kind == kind))
}

// Reading indexed Router fields alone changes neither which pages keep history nor the session.
pub(crate) fn expanded(plan: &Plan) -> bool {
    has_peers(plan)
        || retained(plan)
        || plan.router.is_some() && (reached(plan).tab || reached(plan).record)
}

pub(crate) fn retained(plan: &Plan) -> bool {
    plan.slots.iter().any(|s| s.owner.is_some()) || multiple_roots(plan) || back_or_select(plan)
}
pub(crate) fn first_root(plan: &Plan) -> Option<usize> {
    let root = plan.routes.iter().position(|r| r.tab).unwrap_or(0);
    plan.routes.get(root).filter(|r| !r.notfound).map(|_| root)
}
pub(crate) fn roots(plan: &RawPlan) -> impl Iterator<Item = (usize, &RoutesRow)> + Clone {
    plan.routes
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.notfound && r.parent.is_none())
}

pub(crate) fn multiple_roots(plan: &Plan) -> bool {
    roots(plan).nth(1).is_some() || tab_contexts(plan)
}

pub(crate) fn declared_ancestors(plan: &RawPlan, index: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(index), |&i| {
        Some(plan.routes.get(i)?.parent?.0 as usize)
    })
    .skip(1)
}

// A top-level destination opens above the first tab, implicit when none is declared. A tab starts a
// stack, also when it is declared under a page.
pub(crate) fn stack_parent(plan: &Plan) -> impl Fn(&RoutesRow) -> Option<u32> + Copy {
    let root = first_root(plan).map(|i| (plan.routes[i].name, i as u32));
    move |r| {
        if r.tab || root.is_some_and(|(name, _)| r.name == name) {
            return None;
        }
        let implicit = root.filter(|_| !r.notfound);
        r.parent.map(|p| p.0).or(implicit.map(|(_, i)| i))
    }
}

/// The routes that start a stack, in the order of `nav.tabs`.
pub(crate) fn stacks<'p>(
    plan: &'p Plan,
) -> impl Iterator<Item = (usize, &'p RoutesRow)> + Clone + 'p {
    let parent = stack_parent(plan);
    (plan.routes.iter().enumerate()).filter(move |(_, r)| !r.notfound && parent(r).is_none())
}

pub(crate) fn tab_entries(plan: &Plan) -> String {
    crate::resource::comma(
        stacks(plan)
            .enumerate()
            .map(|(i, (_, r))| format!("{}:{i}", crate::resource::quote(plan.str(r.name)))),
    )
}

/// Whether a guard can refuse the first page of a tab beside other tabs, which resets the router.
pub(crate) fn refusable_tabs(plan: &Plan) -> bool {
    let parent = stack_parent(plan);
    stacks(plan).nth(1).is_some()
        && plan.route_guards.iter().any(|g| {
            let row = &plan.routes[g.route.0 as usize];
            parent(row).is_none() || peer_tab(row).is_some()
        })
}

/// Whether a request that runs at a sign-out can change what a guard's source answers.
pub(crate) fn fence_calls(plan: &Plan) -> bool {
    !sources::guard_sources(plan).is_empty() && !plan.mutations.is_empty() && operations(plan).reset
}

fn record_key(plan: &Plan) -> serde_json::Value {
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.scope_key_builds);
    let text = |id| plan.str(id);
    let parent = stack_parent(plan);
    let row = |r: &RoutesRow| (text(r.name), text(r.pattern), parent(r), r.tab, r.notfound);
    let routes: Vec<_> = plan.routes.iter().map(row).collect();
    let query: Vec<_> = plan.query_params.iter().map(|q| text(q.name)).collect();
    // When the capture rule changes, advance its version so older entries of every
    // sensitive publication become foreign.
    const SAVED_PATH_RULE_VERSION: u32 = 1;
    let version = private_paths(plan).then_some(SAVED_PATH_RULE_VERSION);
    let peers: Vec<_> = plan
        .routes
        .iter()
        .filter(|r| peer_tab(r).is_some())
        .map(|r| text(r.name))
        .collect();
    if peers.is_empty() {
        json!([routes, query, expanded(plan), version])
    } else {
        json!([routes, query, expanded(plan), version, {"peers": peers}])
    }
}

pub(crate) use kept::scope_key;

/// Whether a visit that the history restores can show other pages than its document, or give one
/// of them other state: the view draws the visits below the top one, or a page keeps its state.
pub(crate) fn reopens(plan: &Plan) -> Result<bool, String> {
    let several = crate::regions::draws_stack(plan) || crate::regions::every_tab(plan);
    Ok(several || scope_key(plan)?.1)
}

pub(crate) fn activated(plan: &Plan, development: bool) -> bool {
    plan.router.is_some()
        && (development || enabled(plan) || moving_stack(plan) || split::watched(plan))
        && plan.facts.cold_region.is_none()
}

pub(crate) fn dialog_or_popover(plan: &Plan, site: usize) -> bool {
    props::has_prop(plan, site, PropId::Popover)
        || nodes::plan_element(plan, &plan.node(exact_plan::NodesId(site as u32)))
            .is_ok_and(|(tag, _)| tag == "dialog")
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) deferred_local: bool,
    pub(crate) cold_opener: bool,
    pub(crate) has_continuation: bool,
    pub(crate) startup: bool,
    pub(crate) data_module: bool,
    pub(crate) kept_windows: (bool, bool),
    pub(crate) hydrate: bool,
}

// Only the data split knows which views moved. Leave its hooks intact,
// removing the empty alternatives before selecting surrounding branches.
pub(crate) fn split_hooks(source: &str, deferred: bool) -> String {
    if deferred {
        source.replace("/*}else{*//*}split-blur*/", "/*}split-blur*/")
    } else {
        select_template(source, "split-blur", false)
    }
}

// Split fields cannot redirect, but their requests and timers still run after the stamp.
pub(crate) fn defers_until_stamp(plan: &Plan, data_module: bool) -> bool {
    crate::active::departing_field(plan)
        || !plan.route_guards.is_empty() && operations(plan).reset
        || crate::commands::selected(plan).replays_window(plan, data_module)
}

/// Whether the router keeps more than one stack, so that one can be left.
pub(crate) fn tab_contexts(plan: &Plan) -> bool {
    plan.routes.iter().filter(|r| !r.notfound && r.tab).count() >= 2
}

pub(crate) fn peer_tab(row: &RoutesRow) -> Option<usize> {
    (row.presentation == exact_plan::RoutePresentation::Peer).then_some(row.parent?.0 as usize)
}

pub(crate) fn has_peers(plan: &Plan) -> bool {
    plan.routes.iter().any(|r| peer_tab(r).is_some())
}

pub(crate) fn session(plan: &Plan, options: Session) -> Result<String, String> {
    let first = plan.nodes_at(None, None).next();
    let (root, _) = first.ok_or("route landing needs a root node")?;
    let root = format!("r.querySelector('[data-k=n{root}]')");
    let adaptive = !plan.route_splits.is_empty();
    let split = plan.facts.split_navigation;
    let sites = || plan.nodes.iter().enumerate();
    let frames = sites()
        .filter(|(_, node)| visit_row(plan, node).is_some() || single_visit(plan, node))
        .map(|(site, _)| format!("[data-k^='n{site}[']"))
        .collect::<Vec<_>>();
    let query = |selector: &str| format!("r.querySelector(`{selector}`)||{root}");
    let key = r#"[data-k$=',"${visit[0]}:0"]]']"#;
    let pane = match frames.as_slice() {
        _ if split && adaptive => query(r#"[data-exact-visit="${visit[0]}"]"#),
        [] => root,
        [frame] => query(&format!("{key}{frame}")),
        _ => query(&format!("{key}:is({})", frames.join(","))),
    };
    let overlay = (0..plan.nodes.len()).any(|id| {
        dialog_or_popover(plan, id)
            || props::literal(plan, id, PropId::AccessibilityRole).as_deref() == Some("menu")
    });
    let redirects = plan.facts.blur_redirects();
    let authored = crate::regions::redirects(plan);
    let blur = crate::active::focused_field(plan, redirects && authored);
    let parameters = |r: &RoutesRow| codec::parameterized(plan.str(r.pattern));
    let mut parents = plan.routes.iter().filter_map(|row| row.parent);
    let captured_parent = parents.any(|id| parameters(&plan.routes[id.0 as usize]));
    let root = first_root(plan);
    let captured_root = root.is_some_and(|i| parameters(&plan.routes[i]));
    let parameterized = plan.routes.iter().any(parameters);
    let fallback = plan.routes.iter().any(|r| r.notfound);
    let redo = plan.routes.len() > 1 || fallback || parameterized || !plan.query_params.is_empty();
    let ops = operations(plan);
    let native = ops.native_pop;
    let routed_input = input(plan);
    let task = redo || routed_input || ops.store;
    let carry = routed_input || ops.store && ops.shorten;
    let mut source = scroll_session(plan, task, carry, native, options.kept_windows)?;
    let framed = plan.nodes.iter().any(|node| entry_frame(plan, &node));
    // A list beside its detail is not on top.
    let hidden = pick(split, ":not([data-route-top=false] *)");
    let headings = format!("' :is(h1,h2,h3,h4,h5,h6,[role=heading]){hidden}'");
    source = source.replace("/*headings*/", &headings);
    source = select_template(&source, "arrival-header", split || !adaptive);
    let pane_frames = pane_frames(plan);
    let frame = choose(pane_frames, "data-route-pane", "data-route-frame");
    source = source.replace("/*frame*/", frame);
    source = select_template(&source, "pane-frame", pane_frames);
    let embed = plan.facts.embed_non_doc.get();
    let guarded = !plan.route_guards.is_empty();
    // The page around an embedded app has a fragment of its own.
    let own = format!("const location={{hash:{}}};", requests::OWN_HASH);
    let source = source.replace("/*own-hash*/", pick(embed, &own));
    let source = select_template(&source, "embed", embed);
    let waits = options.data_module && crate::regions::holds_waits(plan, redirects);
    let source = split_hooks(&source, waits);
    let source = select_template(&source, "keep-arrival", options.has_continuation);
    // A guard or an action can answer a link with another page than its address names.
    let elsewhere = (authored || guarded) && !redirects;
    let source = select_template(&source, "redirect-link", elsewhere);
    let source = select_template(&source, "commit-blur", redirects);
    let source = select_template(&source, "authored-link", authored);
    let after_history = defers_until_stamp(plan, options.data_module);
    let timed = after_history && !plan.timers.is_empty();
    let source = select_template(&source, "timed-commit", timed);
    let source = select_template(&source, "retry-receipt", native && after_history);
    let source = select_template(&source, "retry-stamp", after_history);
    let editor = split::editor(plan);
    let shell = plan.facts.route_options.client_shell;
    let autofocus = crate::autofocus::on_arrival(plan);
    let source = select_template(&source, "split-editor", editor);
    let source = select_template(&source, "split-ime", split::composition(plan));
    let source = select_template(&source, "editor-only", !shell);
    let source = select_template(
        &source,
        "mount-arrival",
        autofocus && crate::autofocus::mounts_later(plan, true),
    );
    let source = select_template(&source, "late-field", resource_heading::late_field(plan));
    let source = select_template(&source, "arrival-autofocus", autofocus);
    let source = select_template(&source, "field-blur", !blur.is_empty());
    let source = select_template(&source, "blur-handler", embed || !blur.is_empty());
    let source = select_template(&source, "tx-split", plan.facts.tx_split);
    let source = select_template(&source, "cold-continuation", crate::regions::eligible(plan));
    let source = select_template(&source, "continuation", options.has_continuation);
    let source = select_template(&source, "startup", options.startup);
    let source = select_template(&source, "refresh", requests::refreshable(plan));
    let mut source = select_template(&source, "hydrate", options.hydrate);
    let sweep = !options.deferred_local && crate::mutation::order_route_gates(plan, &mut source)?;
    let esm = crate::app_data::esm::enabled(plan);
    let esm_sweep = esm && crate::mutation::repeat_page_gates(plan);
    let client = plan.facts.app_module.client.is_some();
    let source = select_template(&source, "client", client);
    let source = select_template(&source, "esm-sweep", esm_sweep);
    let source = select_template(&source, "esm-batch", esm && !esm_sweep);
    let source = select_template(&source, "gate-sweep", sweep);
    let source = select_template(&source, "platform-gates", sources::platforms(plan));
    let source = select_template(&source, "page-gates", !plan.resource_pages.is_empty());
    let source = select_template(&source, "input-gates", sources::tracks_inputs(plan));
    let source = select_template(&source, "world-gates", plan.facts.worlds.reads_records());
    let source = select_template(&source, "route-gates", !plan.resources.is_empty());
    let bare = crate::tx_opt::no_resources(plan, plan.facts.development);
    let source = select_template(&source, "route-delivery", !options.deferred_local && !bare);
    let source = select_template(&source, "tab-focus", plan.routes.iter().any(|r| r.tab));
    let visit_params = parameterized || options.has_continuation;
    let source = select_template(&source, "path-params", parameterized);
    let source = select_template(&source, "visit-params", visit_params);
    let source = select_template(&source, "ancestor", captured_parent || captured_root);
    let source = select_template(&source, "fallback", fallback);
    let has_id_queries = plan.route_params.iter().any(|p| p.is_query && p.identity);
    let source = select_template(&source, "id-queries", has_id_queries);
    let source = sources::mark_reset(plan, &source)?;
    let source = select_template(&source, "router-store", ops.store);
    let source = select_template(&source, "project-router", ops.capture_on_write);
    let source = select_template(&source, "guard-reset", refusable_tabs(plan));
    let source = select_template(&source, "refusable-tabs", ops.reset && refusable_tabs(plan));
    let source = select_template(&source, "fence-calls", fence_calls(plan));
    // A guard drops the refused visit before it opens the page that it names.
    let source = select_template(&source, "back", ops.back || guarded);
    let asks = !sources::guard_sources(plan).is_empty();
    let source = select_template(&source, "asks", asks);
    let drop = plan.facts.route_options.restored.as_deref();
    let restored = drop.is_some();
    let saves = crate::web_persist::fences(plan);
    let source = select_template(&source, "stays", asks || restored || client || saves);
    let source = select_template(&source, "asked", options.data_module && shell);
    let fresh = plan.facts.route_options.fresh.is_some();
    let source = select_template(&source, "fresh", fresh);
    let source = select_template(&source, "restored", restored);
    let source = crate::web_persist::with_drop(&source, drop);
    let source = select_template(&source, "saves", saves);
    let source = select_template(&source, "guards", guarded);
    let source = select_template(&source, "local-fence", (guarded || fresh) && ops.reset);
    let source = select_template(&source, "auth-fence", guarded || fresh);
    let source = select_template(&source, "modal", split::has_presentation(plan));
    let source = select_template(&source, "stacked", split::stacked_sheets(plan));
    let source = select_template(&source, "sheets", split::declared_sheets(plan));
    let tabs = tab_contexts(plan);
    let source = select_template(&source, "tab-contexts", tabs);
    let source = select_template(&source, "reset", crate::app_data::client::resets(plan));
    let source = select_template(&source, "select", ops.select);
    let expanded = expanded(plan);
    let source = select_template(&source, "root-match", checks_root(plan));
    let source = select_template(&source, "peers", has_peers(plan));
    let source = select_template(&source, "tabs", expanded);
    let source = select_template(&source, "replace", ops.replace);
    let other_tabs = multiple_roots(plan);
    let source = select_template(&source, "other-tabs", other_tabs);
    let fixed_root = fallback && !other_tabs && !parameterized;
    let mut source = select_template(&source, "fixed-root", fixed_root && root.is_some());
    if fallback || !expanded {
        let root = match root {
            Some(root) if !expanded || fixed_root || !visit_params => format!("routeRows[{root}]"),
            _ => "routeRows.find(r=>!r.notfound&&r.parent===null)".into(),
        };
        source.patch("/*fallback.root*/", &root)?;
    }
    let slots = crate::resource::slots(plan);
    let source = kept::session(plan, &source, plan.facts.development)?;
    let source = select_template(&source, "tab-jump", shell && tabs);
    let source = select_template(&source, "split-push", adaptive);
    let source = select_template(&source, "mint-id", redo || ops.replace);
    let source = select_template(&source, "redo", redo);
    let source = select_template(&source, "saved-router", redo && ops.saved);
    let source = select_template(&source, "stamp-skip", !slots.is_empty());
    let mut index = Default::default();
    let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut index);
    let outside = |id| !entry_frame(plan, &plan.node(id));
    let above = |i| mounts.can_mount_through(exact_plan::NodesId(i as u32), outside);
    let popover = framed
        && (0..plan.nodes.len()).any(|i| props::has_prop(plan, i, PropId::Popover) && above(i));
    let keep = popover || framed && sites().any(|(i, node)| props::dialog(plan, &node) && above(i));
    // With blur handlers the old panes are still mounted. Otherwise the list can already be
    // the top pane when Back decides whether to leave its control focused.
    let source = select_template(&source, "split-return", native && split);
    // :is() ignores an unknown :popover-open. Match :focus so a nested field still blurs.
    let widgets = popover && (has_href(plan) || crate::press_keys::selected(plan));
    let source = select_template(&source, "popover-widgets", widgets);
    let source = select_template(&source, "page-popover", popover);
    let source = select_template(&source, "page-overlay", keep);
    let source = select_template(&source, "cold-opener", options.cold_opener);
    // A pending request has no state for the next Back. Look up its new destination only
    // if it is still on screen at the end of the task.
    let source = select_template(&source, "native-pop", native);
    // Keep the same restore function in a data module and its whole-page equivalent.
    let direct = !plan.facts.tx_split && !crate::route_scroll::places(plan);
    let module = options.data_module || options.has_continuation;
    let plain = direct && !module && !plan.facts.route_options.slide;
    let shared = plain && !plan.facts.development && crate::regions::data_blockers(plan).is_empty();
    let source = select_template(&source, "inline-focus", plain && !shared);
    // Boot opens an empty stack. Later live writes on a single stack preserve its root.
    let source = select_template(&source, "empty-stack", expanded || native);
    let source = select_template(&source, "development", plan.facts.development);
    // Back or Forward can make a visit again with a new ID. A saved path then needs its loop.
    let visits = crate::active::visit_loop(plan);
    let source = crate::tx_opt::tab_index(plan, source);
    let pages = plan.nodes.iter().filter(|node| entry_frame(plan, node));
    let rows = pages
        .filter_map(|node| plan.repeat_regions(node.arm).next())
        .chain(visits)
        .collect::<std::collections::BTreeSet<_>>();
    // When every frame belongs to one loop, its index is known before publication.
    let owner = rows.first().copied().filter(|_| rows.len() == 1);
    // With no scroll record or deferred capture, only the focused node needs its frame.
    let source = select_template(&source, "inline-owner", direct && framed && owner.is_some());
    let source = select_template(&source, "one-frame", owner.is_some());
    let frame_of = format!("node.closest('[{frame}]')?/*visit-loop*/:null");
    let source = source.replace("/*frame-of*/", &frame_of);
    let text = rows
        .into_iter()
        .any(|row| !crate::route_scroll::item_key(plan, plan.region(row).key));
    let source = select_template(&source, "text-visit", text);
    let visits = owner.or(visits).map(|row| row.0.to_string());
    let source = source.replace("/*visit-loop*/", visits.as_deref().unwrap_or("null"));
    let source = select_template(&source, "frame-walk", framed);
    let source = select_template(&source, "headings", resource_heading::possible(plan));
    let framed = framed || visits.is_some();
    let source = select_template(&source, "frame-record", plan.facts.development || framed);
    let source = select_template(&source, "visit-frame", framed);
    // The templates use explicit statement boundaries. Authored strings enter after this step.
    let source: String = source.lines().map(str::trim).collect();
    const OVERLAY: &str = "||[...r.querySelectorAll(':is(dialog[open],:popover-open),[role=menu]:not([popover])')].some(routeVisible)";
    const EMBED_MODAL: &str = "||!!(typeof document==='object'&&document.querySelector?.('dialog:modal')&&!r.closest?.('dialog:modal'))";
    let arrival_overlay = [pick(overlay, OVERLAY), pick(embed, EMBED_MODAL)].concat();
    // A navigationSplit push moves focus into the detail. Adaptive columns
    // keep focus in an interactive list while its selected detail changes.
    let width = pick(split::bound(plan), ":not([data-route-width])");
    let exclude = choose(adaptive, ":not([data-route-list])", width);
    let covered = format!("[data-route-top=false]{exclude}");
    let cover = pick(split, format!(",{covered},{covered} *"));
    crate::bindings::hooks(
        &source,
        &[
            ("/*arrival.cover*/", &cover),
            ("/*arrival.pane*/", &pane),
            ("/*arrival.overlay*/", &arrival_overlay),
            ("/*route.blur*/", &blur),
            ("/*undrawn*/", &crate::regions::skip_undrawn(plan)[1]),
        ],
    )
}
pub(crate) fn development(plan: &Plan) -> String {
    let source = select_template(include_str!("route-dev.js"), "tabs", expanded(plan));
    source.lines().map(str::trim).collect()
}
pub(crate) fn wrap_direct_handlers(plan: &Plan, development: bool) -> bool {
    plan.router.is_some()
        && !development
        && !crate::resource::transactional(plan)
        && plan.mutations.is_empty()
        && plan.timers.is_empty()
        && !plan.multiple_handlers()
        && !crate::resource::guarded(plan, None)
}

pub(crate) fn entry_frame(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    // The last pair in the frame key must belong to the visit itself.
    let nearest = |row| plan.repeat_regions(node.arm).next() == Some(row);
    single_visit(plan, node) || joined(plan) && visit_row(plan, node).is_some_and(nearest)
}

/// Whether the elements with a pane mark are the visits' frames, in the document as in the live
/// rows. The mark then stands for the frame, whose key the key of the element ends with.
pub(crate) fn pane_frames(plan: &Plan) -> bool {
    *plan.facts.pane_frames.get_or_init(|| {
        joined(plan)
            && !split::selected(plan)
            && crate::resource::outlet_key(plan).is_some()
            && plan.nodes.iter().enumerate().all(|(site, node)| {
                let pane = split::pane(plan, site);
                let view = node.node_type == exact_kernel_style::NodeType::View as u8;
                pane == entry_frame(plan, &node)
                    && (!pane || view && crate::output::marks_page(plan, &node))
                    && !crate::resource::navigation_shell(plan, exact_plan::NodesId(site as u32))
            })
    })
}

pub(crate) fn commit_body(plan: &Plan, routed: bool) -> &'static str {
    if routed && plan.facts.route_blur.get() {
        "routeCommit();"
    } else if routed {
        "patch(r,prepared);routeCommit();"
    } else {
        "patch(r,prepared);"
    }
}
pub(crate) fn session_template() -> Result<String, String> {
    crate::bindings::hooks(
        include_str!("route-session.js"),
        &[
            ("/*route.path*/", include_str!("route-path.js").trim()),
            ("/*route.valid*/", include_str!("route-valid.js").trim()),
            ("/*route.ancestor*/", ROUTE_ANCESTOR.trim()),
        ],
    )
}
#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
