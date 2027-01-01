//! Compile the plan's typed URL codec and static redirects. Guards run after
//! slot initialization so the same URL reader works at cold entry (LLP 1212 D4).

use crate::control_emission::{choose, select};
use crate::events::Template;
use crate::plan::Plan;
use crate::resource::{comma, quote};
use serde_json::{json, Value as Json};
use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, DefaultHasher, Hash};

/// One route: the row that the page keeps, and what the rows of other routes read of it.
#[derive(Clone)]
pub(crate) struct RouteSpec {
    row: Json,
    pub name: String,
    pattern: String,
    parent: Option<u32>,
    tab: bool,
    notfound: bool,
    query_names: Vec<String>,
}

impl RouteSpec {
    pub(crate) fn path_params(&self) -> impl Iterator<Item = &str> {
        let pattern = if self.notfound { "" } else { &self.pattern };
        pattern.split('/').filter_map(|part| part.strip_prefix(':'))
    }
}

#[derive(Clone)]
pub(crate) struct CodecSpec {
    pub routes: Vec<RouteSpec>,
    shared_queries: Vec<String>,
    options: Options,
    /// The source pattern, the target route, its captures and the status of each redirect.
    pub redirects: Vec<Json>,
    has_splits: bool,
    has_open_window: bool,
    checks_root: bool,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Options {
    #[serde(with = "ExternalPaths")]
    pub(crate) external_paths: contract_syntax::ExternalPaths,
    pub(crate) client_shell: bool,
    /// The document of an embedded app stands for all of its routes.
    pub(crate) embedded: bool,
    /// The app is a part of another page, which can make the element around it inert.
    pub(crate) hosted: bool,
    /// A stylesheet in the site's head can supply percentage scroll padding.
    pub(crate) head_scroll_padding: bool,
    pub(crate) sheets: std::collections::BTreeSet<String>,
    /// The page carries the script that captures a page change, for any of the three below.
    pub(crate) slide: bool,
    pub(crate) page_slide: bool,
    pub(crate) page_fade: bool,
    pub(crate) page_motion: bool,
    preserve_query_order: bool,
    pub(crate) reserve_literals: bool,
    pub(crate) stack_hash: bool,
    /// Whether scroll boxes carry the attribute that the route session selects them by.
    /// A page's plan keeps only its own rows, so the app's plan decides for all of them.
    pub(crate) mark_scrollers: bool,
    numbered_queries: Vec<String>,
    /// Routes the author requires to load separately (LLP 1177.022.000 D3).
    pub(crate) separate: Vec<String>,
    /// The head script `past-page.js`, in an app that calls `reset` and owns its page.
    pub(crate) fresh: Option<String>,
    /// The script that removes that app's `restore` states from the tab's storage, if it has any.
    /// A `reset` in any tab ends them. In a tab that hears of it the keys go at once, because the
    /// turn can be deferred or refused. The next accepted turn clears the screen (`routeRestart`).
    pub(crate) restored: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(remote = "contract_syntax::ExternalPaths")]
struct ExternalPaths {
    prefixes: Vec<String>,
    exact: Vec<String>,
}

pub(crate) fn read_options(plan: &mut Plan, manifest: &Json) -> Result<(), String> {
    let opts = &manifest["web_routes"];
    plan.facts.route_options.external_paths = contract::external_paths(manifest)?;
    plan.facts.route_options.preserve_query_order = opts["preserve_query_order"] == true;
    plan.facts.route_options.client_shell = opts["client_shell"] == true;
    plan.facts.route_options.slide = opts["transition"] == "slide";
    plan.facts.route_options.page_fade = opts["transition"] == "fade";
    if plan.facts.route_options.client_shell && plan.router.is_none() {
        return Err("web_routes.client_shell requires a router at /".into());
    }
    plan.facts.route_options.separate = contract::separate_routes(manifest, plan)?;
    let shared = exact_core_route::check_open_patterns(plan) == Ok(true);
    let plain = plan.route_params.is_empty() && plan.redirects.is_empty();
    let admits = |r: &str, s: &str, v: &str| exact_core_route::capture_admits(plan, r, s, v);
    plan.facts.route_options.reserve_literals = shared
        || plain && opts["reserved_literals"] == true
        || contract_types::routes::shares_pages(&exact_core_route::route_table(plan), admits);
    if let Some(names) = opts["numbered_queries"].as_array() {
        for name in names {
            let base = name.as_str().unwrap_or_default();
            if !plan.query_params.iter().any(|q| plan.str(q.name) == base)
                || plan.route_params.iter().any(|p| plan.str(p.name) == base)
            {
                return Err(format!("Unknown or scoped numbered query {name}"));
            }
            plan.facts.route_options.numbered_queries.push(base.into());
        }
    }
    Ok(())
}

impl CodecSpec {
    /// Build a codec specification from a compiled [`Plan`].
    pub(crate) fn from_plan(plan: &Plan) -> Self {
        let query_name = |q: &exact_plan::QueryParamsRow| plan.str(q.name).to_owned();
        let shared_queries = plan.query_params.iter().map(query_name).collect();
        let stack_parent = super::stack_parent(plan);
        let route = |r: &exact_plan::RoutesRow| {
            use exact_plan::RoutePresentation::*;
            let (name, pattern) = (plan.str(r.name), plan.str(r.pattern));
            let parts = split_parts(pattern, r.notfound);
            let canonical = exact_location::url::canonical(pattern);
            let spell = split_parts(&canonical, r.notfound);
            let mut row = json!({"name": name, "parts": parts, "parent": stack_parent(r)});
            if r.notfound {
                row["notfound"] = json!(true);
            }
            match r.presentation {
                Push => {}
                Peer => row["peer"] = json!(true),
                Sheet => row["presentation"] = json!("sheet"),
                FullScreen => row["presentation"] = json!("fullscreen"),
                ModalOnCompact => row["presentation"] = json!("modalOnCompact"),
            }
            // Test the capture marker before decoding. An escaped colon is literal.
            if pattern.contains('%') {
                row["literals"] = json!(pattern_literals(&pattern[1..]));
            }
            if spell != parts {
                row["spell"] = json!(spell);
            }
            if let Some(pages) = plan.route_static_pages(r) {
                row["pages"] = json!(pages);
            }
            RouteSpec {
                row,
                name: name.to_owned(),
                pattern: pattern.to_owned(),
                parent: r.parent.map(|p| p.0),
                tab: r.tab,
                notfound: r.notfound,
                query_names: Vec::new(),
            }
        };
        let mut routes: Vec<_> = plan.routes.iter().map(route).collect();
        for p in &plan.route_params {
            use exact_plan::RouteParamKind::*;
            let route = &mut routes[p.route.0 as usize];
            let name = plan.str(p.name);
            let mut push = |key: &str, value| match &mut route.row[key] {
                Json::Array(values) => values.push(value),
                none => *none = json!([value]),
            };
            if p.is_query && p.required {
                push("req", json!(name));
            }
            if p.is_query && p.identity {
                push("idQ", json!([name, plan.str(p.default_value)]));
            }
            if p.is_query {
                route.query_names.push(name.to_owned());
            }
            route.row["types"][name] = match p.kind {
                Text => continue,
                SafeUint => json!("u"),
                SafeInt => json!("i"),
                Bool => json!("b"),
                Enum => {
                    let values = plan.str(p.enum_values).split(',');
                    values.filter(|s| !s.is_empty()).collect()
                }
            };
        }
        let redirect = |rd: &exact_plan::RedirectsRow| {
            let target = plan.routes.get(rd.to_route.0 as usize)?;
            let from = plan.str(rd.from_pattern);
            let mut parts: Vec<_> = split_parts(from, false)
                .into_iter()
                .map(Cow::from)
                .collect();
            // The browser compares decoded segments. Text that starts with a colon would read
            // as a capture, and an invalid source belongs to the host, so both stay as written.
            if exact_location::url::web_path_key(from, true).is_some() {
                for part in parts.iter_mut().filter(|p| p.contains('%')) {
                    let text = exact_location::decode_url(part, false);
                    if !text.starts_with(':') {
                        *part = text.into();
                    }
                }
            }
            let pairs = plan.str(rd.param_map).split(',');
            let captures: Vec<_> = pairs.filter_map(|pair| pair.split_once('=')).collect();
            let status = rd.status as u16;
            Some(json!([parts, plan.str(target.name), captures, status]))
        };
        Self {
            routes,
            shared_queries,
            options: plan.facts.route_options.clone(),
            redirects: plan.redirects.iter().filter_map(redirect).collect(),
            has_splits: !plan.route_splits.is_empty(),
            has_open_window: crate::route_window::enabled(plan),
            checks_root: super::checks_root(plan),
        }
    }

    pub(crate) fn param_names(&self) -> Vec<String> {
        self.param_names_by(|name| name)
    }

    /// The names under a key of the caller's choice, so a test can count the comparisons. The
    /// hasher is a fixed one, which makes that count the same in every run.
    pub(super) fn param_names_by<'a, K: Eq + Hash>(
        &'a self,
        mut key: impl FnMut(&'a str) -> K,
    ) -> Vec<String> {
        let mut seen = HashSet::<K, BuildHasherDefault<DefaultHasher>>::default();
        let names = self.routes.iter().flat_map(RouteSpec::path_params);
        let first = names.filter(|name| seen.insert(key(name)));
        first.map(str::to_owned).collect()
    }

    fn all_query_names(&self) -> Vec<String> {
        let mut names = self.shared_queries.clone();
        for name in self.routes.iter().flat_map(|r| &r.query_names) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    fn has_route_scoped_queries(&self) -> bool {
        self.routes.iter().any(|r| !r.query_names.is_empty())
    }

    fn has(&self, key: &str) -> bool {
        self.routes.iter().any(|r| r.row.get(key).is_some())
    }

    pub(crate) fn has_typed_params(&self) -> bool {
        self.has("types")
    }
}

pub(crate) fn prelude_encodes(plan: &Plan) -> bool {
    let mut routes = plan.routes.iter();
    !plan.query_params.is_empty()
        || plan.route_params.iter().any(|p| p.is_query)
        || !plan.redirects.is_empty()
        || crate::route_window::enabled(plan)
        || super::tab_contexts(plan)
        || routes.any(|r| r.notfound || parameterized(plan.str(r.pattern)))
}

pub(crate) fn parameterized(pattern: &str) -> bool {
    pattern.split('/').any(|p| p.starts_with(':'))
}

pub(crate) fn split_parts(pattern: &str, notfound: bool) -> Vec<&str> {
    if notfound || pattern == "/" {
        Vec::new()
    } else {
        pattern.trim_start_matches('/').split('/').collect()
    }
}

pub(crate) fn pattern_literals(pattern: &str) -> Vec<Option<String>> {
    pattern
        .split('/')
        .map(|part| (!part.starts_with(':')).then(|| exact_location::decode_url(part, false)))
        .collect()
}

/// Whether the page that a guard names takes the refused address as `next`.
fn takes_next(plan: &Plan, guard: &exact_plan::RouteGuardsRow) -> bool {
    let next = |id| plan.str(id) == "next";
    (plan.route_params.iter()).any(|p| p.route == guard.redirect_to && p.is_query && next(p.name))
        || plan.query_params.iter().any(|q| next(q.name))
}

pub(crate) fn guards_take_next(plan: &Plan) -> bool {
    plan.route_guards.iter().any(|g| takes_next(plan, g))
}

/// Whether `routePart` keeps the fragment of the opening address for a guard that decides later.
pub(crate) fn keeps_part(plan: &Plan) -> bool {
    crate::resource::sources::guards_wait(plan) && guards_take_next(plan)
}

/// Emit standalone guard admission (`routeGuards`, `routeAdmit`, `routeGuardEnforce`)
/// compiled from full plan predicate bytecode (`plan.route_guards[].predicate`), placed
/// after slot and `resources` declarations in `mutation.rs` so `routeURL` stays pure and
/// free of TDZ (`LLP 1212` D1/D4, `LLP 1212.001` D1/D2/D3).
pub(crate) fn emit_guards(plan: &Plan, reached: &[u32]) -> Result<String, String> {
    if plan.route_guards.is_empty() {
        return Ok(String::new());
    }
    // The tab that the author put a page into; a page beside the tabs opens in any of them.
    let tab_of = |index| {
        std::iter::once(index)
            .chain(super::declared_ancestors(plan, index))
            .find(|&i| plan.routes[i].tab)
            .map(|i| plan.str(plan.routes[i].name))
    };
    let mut by_route = std::collections::BTreeMap::<&str, Vec<String>>::new();
    for g in &plan.route_guards {
        let target = g.redirect_to.0 as usize;
        let predicate = crate::expr::expr(plan, g.predicate)?;
        let resources = comma(plan.route_guard_resources(g).iter());
        let rule = format!(
            "[()=>({predicate})===true,{},{},[{resources}]{}]",
            quote(plan.str(plan.routes[target].pattern)),
            u8::from(takes_next(plan, g)),
            tab_of(target).map_or(String::new(), |name| format!(",{}", quote(name))),
        );
        let route = plan.str(plan.routes[g.route.0 as usize].name);
        by_route.entry(route).or_default().push(rule);
    }
    let rows = by_route
        .iter()
        .map(|(name, rules)| format!("[{},[{}]]", quote(name), rules.join(",")));
    let hold_slot = plan
        .route_hold_slot()
        .and_then(|id| reached.binary_search(&id.0).ok())
        .map(|idx| format!("s{idx}=v;"));
    let settles = crate::resource::sources::guards_wait(plan);
    let reset = super::operations(plan).reset;
    let refusals = super::refusable_tabs(plan);
    let source = select(
        include_str!("route-guards.js"),
        &[
            // Only the first refused root decides the reset. An identical destination keeps
            // its visits. After a signal sent or heard (`routeRefused`) the other windows know.
            // A refused tab that is known to be clean moves nobody. `routeClean` names those tabs
            // and the first visit since which each is clean. A launch and a reset make every visit
            // new. A tab stays clean while every turn refuses it and it holds only its own address.
            // The browser's history can hold more than the page at which a document starts, so
            // `sessionStorage` keeps the names for the browser tab, with the launch that they belong
            // to. Whatever it does not name resets the router. Without any names, a document is a
            // first visit only if the browser tab has no entry of an app yet.
            ("signals", refusals && reset),
            ("fences", reset),
            ("cover", super::operations(plan).cover),
            // A reading of the browser has arrived once its row carries a sequence number.
            ("reads", crate::resource::sources::guards_read(plan)),
            ("part", keeps_part(plan)),
            ("settles", settles),
            ("refusals", refusals),
            // `next` names the page that the visitor asked for, also where a page below it or
            // another tab is the refused one. The page that a guard names can have a guard that
            // reads the router, so `routeGuardEnforce` asks again once that page is open.
            ("next", guards_take_next(plan)),
            ("tabs", plan.routes.iter().any(|row| row.tab)),
            // The compact router has one tab and does not name it.
            ("expanded", super::expanded(plan)),
            // What opens over a refused first page is no sheet, since that page no longer shows.
            // A modal page that is open already stays what it is.
            ("sheets", super::split::declared_sheets(plan)),
        ],
    );
    // A message of another window can arrive before the slots and the guard table exist. Hoist
    // only the binding of `routeAdmit`, so its `typeof` check waits for this assignment.
    let mut js = String::new();
    js.push_script(&source);
    Ok(js
        .replace("/*hold.slot*/", &hold_slot.unwrap_or_default())
        .replace("/*guard.rows*/", &comma(rows)))
}

/// Emit the complete per-app compiled URL prelude directly from `plan`.
pub(crate) fn emit_for_plan(plan: &Plan) -> String {
    emit_codec(&CodecSpec::from_plan(plan))
}

/// Compile a [`CodecSpec`] directly into a compact JavaScript route codec module.
pub(crate) fn emit_codec(spec: &CodecSpec) -> String {
    emit(spec, false)
}

// Only the opening address is observed. Live sessions also read the route
// hierarchy and parameter names when the lists are empty.
pub(crate) fn opening(plan: &Plan) -> String {
    super::emit_url_prelude(plan, || emit(&CodecSpec::from_plan(plan), true))
}

fn emit(spec: &CodecSpec, opening: bool) -> String {
    let param_names = spec.param_names();
    let query_names = spec.all_query_names();
    let has_path_params = !param_names.is_empty();
    let has_queries = !query_names.is_empty();
    let has_fallback = spec.routes.iter().any(|r| r.notfound);
    let has_scoped_queries = spec.has_route_scoped_queries();
    let has_typed = spec.has_typed_params();
    let has_redirects = !spec.redirects.is_empty();

    let tab_contexts: Vec<&str> = spec
        .routes
        .iter()
        .filter(|r| r.tab && !r.notfound && r.path_params().next().is_none())
        .filter(|r| r.row.get("req").is_none())
        .map(|r| r.name.as_str())
        .collect();
    let destinations = spec.routes.iter().filter(|r| !r.notfound && !r.tab).count();
    let has_tab_contexts = tab_contexts.len() >= 2 && destinations > 0;
    let share_contexts = has_tab_contexts && destinations > 1;
    let rows: Vec<Json> = spec
        .routes
        .iter()
        .map(|r| {
            let mut row = r.row.clone();
            if opening {
                row.as_object_mut().expect("route row").remove("parent");
            }
            if has_tab_contexts && !r.notfound && !r.tab {
                if !share_contexts {
                    row["contexts"] = json!(tab_contexts);
                }
                let default = super::locations::ancestor_tab(
                    &tab_contexts,
                    r.parent,
                    spec.routes.len(),
                    |idx| {
                        let row = spec.routes.get(idx as usize)?;
                        Some((&row.name, row.parent))
                    },
                );
                if share_contexts || default.is_some() {
                    row["defaultContext"] = json!(default);
                }
            }
            if has_scoped_queries {
                let mut names: Vec<_> = r.query_names.iter().chain(&spec.shared_queries).collect();
                names.sort_unstable();
                names.dedup();
                row["queries"] = json!(names);
            }
            // Split columns follow declared parents. The stack can add an implicit root.
            if spec.has_splits && !opening && r.parent.is_some() {
                row["up"] = json!(r.parent);
            }
            row
        })
        .collect();
    let mut data = json!({"routeRows": rows});
    let mut keys = vec!["routeRows"];
    if !opening {
        keys.push("paramNames");
        data["paramNames"] = json!(param_names);
    }
    if has_queries {
        keys.push("queryNames");
        data["queryNames"] = json!(query_names);
    }
    if has_redirects {
        keys.push("routeRedirects");
        data["routeRedirects"] = json!(spec.redirects);
    }

    let mut js = format!("const {{{}}}=", keys.join(","));
    js.push_str(&crate::sanitize::escape_inline_script(&data.to_string()));
    js.push(';');
    js.push_script(include_str!("route-url-input.js"));
    let encodes = has_path_params
        || has_queries
        || has_fallback
        || has_redirects
        || spec.has_open_window
        || tab_contexts.len() >= 2;
    js.push_if(encodes, super::ROUTE_ENCODER.trim_end());
    let numbered = !spec.options.numbered_queries.is_empty();
    let codec = select(
        include_str!("route-codec.js"),
        &[
            ("reserved", spec.options.reserve_literals && has_path_params),
            ("spelling", spec.has("spell")),
            ("static-pages", spec.has("pages")),
            ("escaped", spec.has("literals")),
            ("fallback", has_fallback),
            ("literal-first", has_typed && has_path_params),
            ("path-params", has_path_params),
            ("numbered", numbered),
            ("keep-order", spec.options.preserve_query_order),
            ("redirects", has_redirects),
            ("opening", opening),
            ("root-match", spec.checks_root && !opening),
            ("shared-contexts", share_contexts),
            ("contexts", has_tab_contexts),
            ("suffixed", has_queries || has_tab_contexts),
            ("queries", has_queries),
            ("scoped", has_scoped_queries),
            // Without queries only path parameters can remain, and only names need sorting.
            ("names-only", !has_queries && !has_typed),
            ("typed", has_typed),
        ],
    );
    let names = |names: Json| crate::sanitize::escape_inline_script(&names.to_string());
    let query_list = choose(has_scoped_queries, "kept", "ordered");
    js.push_script(
        &codec
            .replace("/*query.list*/", query_list)
            .replace(
                "/*numbered.names*/",
                &names(json!(spec.options.numbered_queries)),
            )
            .replace("/*context.names*/", &names(json!(tab_contexts))),
    );
    js
}

#[cfg(test)]
#[path = "route_codec_tests.rs"]
pub(super) mod tests;
