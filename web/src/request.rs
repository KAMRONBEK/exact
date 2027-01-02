//! Anonymous request documents through CoreEngine (LLP 1153.004).
//! Prepare once alongside the static publication. A `None` answer leaves the
//! request with the static host, including guards that need browser state.
use crate::{census::Census, native_route, output, plan::Plan, projection, route_documents};
use crate::{control_emission::pick, request_answers::app_read, snapshot};
use exact_core_engine::{style_snapshot::RequestPlan, Capability, CoreEngine};
use exact_core_route::{RouteTables, Routes};
use exact_diag::Diagnostic;
use exact_engine_api::{Call, Calls, Engine, Reply, Verdict, Work};
pub use exact_engine_api::{CallFailure, CallFailureKind};
use exact_plan::{RenderPolicy, Value};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

#[path = "request_fetch.rs"]
mod transport;
use transport::Budget;
#[path = "request_document.rs"]
mod interactive;
use interactive::{Answers, Recipe, Shell};
#[path = "request_archive.rs"]
mod archive;
#[path = "request_public.rs"]
mod public;
pub(crate) use archive::Archive;
use archive::Pages;
pub use archive::{build_public, load_public, load_public_at};
use public::Asked;
pub use public::{Ask, Resolve};
#[path = "request_refusal.rs"]
mod refusal;
use refusal::{Cause, Places, Refusal};
pub use transport::{Get, Limits, Upstream};

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub location: Option<String>,
    pub html: String,
    /// For server diagnostics only. Never include this in the response body. It can quote a
    /// parameter or a reply.
    pub refusal: Option<String>,
    /// The resources that the browser asks for: their answer is too long for the document, their
    /// request needs a value that only the browser has, or no host answers their `app.ts` source.
    pub left_out: BTreeSet<String>,
    /// Why reads failed, by resource. For server diagnostics only: the text can name addresses
    /// inside your network, which the page never shows.
    pub failures: Vec<String>,
    cause: Option<Cause>,
    log: Option<String>,
}

impl Answer {
    pub fn headers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("Cache-Control", "no-store"),
            ("Content-Type", "text/html; charset=utf-8"),
        ]
        .into_iter()
        .chain(self.location.as_deref().map(|url| ("Location", url)))
    }

    fn document(status: u16, html: String) -> Self {
        Self {
            status,
            html,
            location: None,
            refusal: None,
            left_out: BTreeSet::new(),
            failures: Vec::new(),
            cause: None,
            log: None,
        }
    }

    fn redirect(status: u16, url: String) -> Self {
        Self {
            location: Some(url),
            ..Self::document(status, String::new())
        }
    }

    fn error(status: u16, why: impl Into<String>) -> Self {
        Self {
            refusal: Some(why.into()),
            ..Self::document(status, String::new())
        }
    }

    fn gateway(status: u16, why: &'static str, resource: Option<&str>) -> Self {
        let refusal = match resource {
            Some(name) => Refusal::resource(name, why),
            None => why.into(),
        };
        Self {
            status,
            ..Self::refused(refusal)
        }
    }

    fn refused(refusal: impl Into<Refusal>) -> Self {
        let Refusal { why, cause } = refusal.into();
        Self {
            cause: Some(cause),
            ..Self::error(500, why)
        }
    }

    fn logged(self, mut log: impl io::Write) -> Self {
        if let Some(line) = &self.log {
            let _ = writeln!(log, "{line}");
        }
        self
    }
}

/// The release plan and document inputs. No request borrows the compiler or app directory.
pub struct Server {
    request: Option<RequestPlan>,
    routes: Arc<RouteTables>,
    policies: BTreeMap<usize, Policy>,
    recipe: Recipe,
    /// The routes that a page with a script can render, and what surrounds their markup.
    interactive: BTreeMap<usize, (Policy, Option<Shell>)>,
    /// The rendered routes that a page with a script can open in place.
    opened: BTreeSet<usize>,
    pages: Pages,
    missing: String,
    lang: Option<String>,
    scheme: &'static str,
    options: crate::routes::codec::Options,
    asset_urls: Arc<BTreeMap<String, String>>,
    asset_dims: Arc<BTreeMap<String, (u32, u32)>>,
    templates: Arc<BTreeMap<String, crate::projection::props::artwork::Symbol>>,
    data_symbols: bool,
    control_paint: BTreeMap<usize, String>,
    control_aliases: BTreeMap<usize, usize>,
    pointer: crate::viewport_pointer::Sheet,
    page_scroll: crate::page_scroll::Facts,
    places: Places,
}

/// Compile, admit and project the ordinary release once. Serve its files alongside this renderer.
pub fn prepare(app: &Path) -> Result<Server, Vec<Diagnostic>> {
    prepare_public(app, &[])
}

/// Prepare as [`prepare`] does, for a host that answers the named sources of `app.ts` itself with
/// [`render_public`]. Name only sources whose answer any visitor may read. To deploy without
/// the app directory, use [`build_public`] at build time and [`load_public`] at startup.
pub fn prepare_public(app: &Path, sources: &[&str]) -> Result<Server, Vec<Diagnostic>> {
    compile(app, sources, None)
}

/// Prepare a renderer for the public origin of this deployment. Read the origin from
/// configuration. Request headers must never choose the destination of a server GET.
pub fn prepare_at(app: &Path, origin: &str) -> Result<Server, Vec<Diagnostic>> {
    prepare_public_at(app, &[], origin)
}

/// Like [`prepare_at`], with the public sources described by [`prepare_public`].
pub fn prepare_public_at(
    app: &Path,
    sources: &[&str],
    origin: &str,
) -> Result<Server, Vec<Diagnostic>> {
    let origin = serving_origin(origin)
        .ok_or_else(|| vec![Diagnostic::new(crate::diagnostic::USAGE, ORIGIN_USAGE)])?;
    compile(app, sources, Some(origin))
}

const ORIGIN_USAGE: &str =
    "Supply https://host[:port] without a path. HTTP is allowed only on loopback.";

fn serving_origin(input: &str) -> Option<String> {
    let (_, authority) = input.split_once("://")?;
    if authority.contains(['/', '?', '#']) {
        return None;
    }
    let origin = contract_types::normalize_http_origin(input).ok()?;
    let url = url::Url::parse(input).ok()?;
    let loopback = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    (url.origin().ascii_serialization() == origin && (url.scheme() == "https" || loopback))
        .then_some(origin)
}

#[derive(Clone, Default)]
pub(crate) struct Preparation {
    public: BTreeSet<String>,
    origin: Option<String>,
    export: bool,
}

impl Preparation {
    fn for_export(sources: &[&str]) -> Box<Self> {
        Box::new(Self {
            public: archive::names(sources),
            origin: None,
            export: true,
        })
    }
}

fn compile(
    app: &Path,
    sources: &[&str],
    origin: Option<String>,
) -> Result<Server, Vec<Diagnostic>> {
    let build = crate::Build {
        app: app.into(),
        out: Default::default(),
        development: false,
        fragment: None,
    };
    let mut census = Census::default();
    census.prepare_requests = Some(Box::new(Preparation {
        public: archive::names(sources),
        origin,
        export: false,
    }));
    let prepared = crate::prepare_recorded(&build, &mut census)?;
    Ok(*prepared.server.expect("request preparation selected"))
}

// The published head already has the base direction and the manifest's
// language override, if the page allows one. Keep the table tag for activation.
fn non_base_language<'a>(plan: &exact_plan::Plan, language: Option<&'a str>) -> Option<&'a str> {
    language.filter(|&tag| {
        plan.locales
            .first()
            .is_some_and(|base| plan.str(base.name) != tag)
    })
}

/// The encoded path and query, with the reader's language tags in preference order.
/// A path alone uses the app's base table.
pub struct Target<'a> {
    pub url: &'a str,
    pub languages: &'a [&'a str],
}

impl<'a, T: AsRef<str> + ?Sized> From<&'a T> for Target<'a> {
    fn from(url: &'a T) -> Self {
        Self {
            url: url.as_ref(),
            languages: &[],
        }
    }
}

/// Compile for a single request. A long-lived host should use [`prepare`] and [`render_compiled`].
pub fn render<'a, R: Read>(
    app: &Path,
    url: impl Into<Target<'a>>,
    limits: Limits,
    fetch: impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync,
) -> Result<Option<Answer>, Vec<Diagnostic>> {
    Ok(render_compiled(&prepare(app)?, url, limits, fetch))
}

/// Render one origin-relative path and query. The host supplies a single-hop
/// transport that observes the given deadline through the last body read.
pub fn render_compiled<'a, R: Read>(
    server: &Server,
    url: impl Into<Target<'a>>,
    limits: Limits,
    fetch: impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync,
) -> Option<Answer> {
    let answer = server.respond(url, limits, fetch, None, Instant::now, false)?;
    Some(answer.logged(io::stderr()))
}

/// Render the page as [`render_compiled`] does, with the scripts of the published page and the
/// answers that settled it. The browser takes over the markup and fetches none of them again.
pub fn render_interactive<'a, R: Read>(
    server: &Server,
    url: impl Into<Target<'a>>,
    limits: Limits,
    fetch: impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync,
) -> Option<Answer> {
    let answer = server.respond(url, limits, fetch, None, Instant::now, true)?;
    Some(answer.logged(io::stderr()))
}

/// Render the page as [`render_interactive`] does. `resolve` answers the sources that
/// [`prepare_public`] named, under the same limits, and can run on several threads at once.
pub fn render_public<'a, R: Read>(
    server: &Server,
    url: impl Into<Target<'a>>,
    limits: Limits,
    fetch: impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync,
    resolve: impl Fn(Ask<'_>) -> Result<Json, CallFailure> + Sync,
) -> Option<Answer> {
    let answer = server.respond(url, limits, fetch, Some(&resolve), Instant::now, true)?;
    Some(answer.logged(io::stderr()))
}

fn request_refusal(why: String) -> Box<Diagnostic> {
    let message = format!(
        "The request renderer cannot prepare the first HTML for `render=request` with {why}."
    );
    let mut error = Diagnostic::new(crate::diagnostic::STATIC, message)
        .lost("The server cannot render this app per request.")
        .fix(exact_diag::Fix::command(
            "Remove the named feature or use `render=client`, then check the app again",
            exact_diag::Applicability::None,
            ["exact", "check", "web"],
        ));
    error.doc = "web/REFERENCE.md#request-rendering".into();
    Box::new(error)
}

// Only the request engine gets absolute URLs. The published script still resolves
// the same paths against the browser's origin, including on later refreshes.
fn request_index(
    plan: &exact_plan::Plan,
    index: Arc<exact_core_engine::IndexTables>,
    origin: Option<&str>,
) -> Result<Arc<exact_core_engine::IndexTables>, Box<Diagnostic>> {
    let mut bound = None;
    for (i, fetch) in plan.fetches.iter().enumerate() {
        if plan.str(fetch.origin) != exact_plan::Plan::SERVING_ORIGIN {
            continue;
        }
        let source = plan.str(plan.sources[fetch.source.0 as usize].name);
        if !plan
            .resources
            .iter()
            .any(|resource| plan.str(resource.source) == source)
        {
            continue;
        }
        let Some(origin) = origin else {
            let name = exact_plan::authored_source(source);
            let message = format!(
                "Source `{name}` needs the serving origin. Call request::prepare_at or \
                 request::prepare_public_at, or load a release with request::load_public_at."
            );
            return Err(Box::new(Diagnostic::new(crate::diagnostic::USAGE, message)));
        };
        let bound = bound.get_or_insert_with(|| plan.clone());
        let url = format!("{origin}{}", plan.str(fetch.url));
        bound.fetches[i].origin = crate::admission::auth::intern(bound, origin);
        bound.fetches[i].url = crate::admission::auth::intern(bound, &url);
    }
    Ok(match bound {
        Some(plan) => exact_core_engine::PlanIndex::new(Arc::new(plan))
            .tables()
            .clone(),
        None => index,
    })
}

impl Server {
    /// The `render=request` routes that no interactive document can answer, each with the reason.
    /// Every request for one answers 500. Log them at startup and serve their published pages.
    pub fn refusals(&self) -> impl Iterator<Item = (&str, &str)> {
        let routes = self.interactive.iter();
        routes.filter_map(|(&route, (policy, _))| match policy {
            Policy::Refuse(refusal) => {
                Some((&*self.routes.table.routes[route].pattern, &*refusal.why))
            }
            _ => None,
        })
    }

    pub(crate) fn from_publication(
        plan: &Plan,
        census: &Census,
        shared: &route_documents::Shared,
        files: &BTreeMap<String, Vec<u8>>,
        openers: native_route::Openers,
        keys: BTreeMap<String, crate::tab_keys::Selection>,
        row_paths: BTreeSet<String>,
    ) -> Result<Self, Box<Diagnostic>> {
        let pages = Pages::new(shared, openers, keys, row_paths)?;
        let places = if census.check_only {
            Places::default()
        } else {
            Places::new(plan)
        };
        Self::from_pages(plan, census, pages, places, files, false)
    }

    fn from_pages(
        plan: &Plan,
        census: &Census,
        shared: Pages,
        places: Places,
        files: &BTreeMap<String, Vec<u8>>,
        loading: bool,
    ) -> Result<Self, Box<Diagnostic>> {
        let routing = plan.shared_routing();
        let routes = routing
            .routes
            .map_err(projection::unsupported)?
            .ok_or_else(|| projection::unsupported("Declare a router for request rendering"))?;
        let missing = if plan.routes.iter().any(|r| r.notfound) {
            files
                .get("404.html")
                .map(|bytes| String::from_utf8(bytes.clone()))
                .transpose()
                .map_err(|e| projection::unsupported(e.to_string()))?
                .unwrap_or_default()
        } else {
            String::new()
        };
        let config = census
            .prepare_requests
            .as_ref()
            .expect("request preparation selected");
        let verify_all = loading || config.export;
        let public = &config.public;
        public::check(plan, public).map_err(projection::unsupported)?;
        let recipe = Recipe::new(plan, census, &shared, files, public);
        let packages = public::package_reads(plan);
        let mut policies = BTreeMap::new();
        let mut interactive = BTreeMap::new();
        // The one document of a client shell has the markup of its root page. It comes first, so that
        // it is the shell of each request page: the host sends its policy with all of them.
        let one = (shared
            .client_shell
            .then(|| crate::routes::requests::samples(plan)))
        .into_iter()
        .flatten()
        .map(|sample| (sample, "/", "index.html"));
        let own = shared
            .routes
            .iter()
            .map(|(sample, file)| (sample.clone(), sample.as_str(), file.as_str()));
        for (sample, published, file) in one.chain(own) {
            let Some(i) = plan.route_pattern(&sample) else {
                continue;
            };
            if plan.routes[i].render != RenderPolicy::Request {
                continue;
            }
            policies
                .entry(i)
                .or_insert_with(|| policy(plan, &routes, &sample, None));
            let (decision, shell) = interactive.entry(i).or_insert_with(|| {
                let mut decision = policy(plan, &routes, &sample, Some(config));
                if matches!(decision, Policy::Render(..)) {
                    if let Some(why) = public::required_package(plan, &packages, i) {
                        decision = Policy::Refuse(why);
                    }
                }
                (decision, None)
            });
            // A pattern and its concrete entries share a policy and one rendering shell.
            // Export and load also verify each entry and pages left to a browser guard.
            let keep = matches!(decision, Policy::Render(..)) && shell.is_none();
            if matches!(decision, Policy::Refuse(_)) || !keep && !verify_all {
                continue;
            }
            let html = files
                .get(file)
                .and_then(|bytes| std::str::from_utf8(bytes).ok());
            let page = html
                .ok_or_else(|| Refusal::from("Missing request document"))
                .and_then(|html| {
                    Shell::new(plan, census, &recipe, &shared, (published, file), html)
                });
            match page {
                Ok(page) if keep => *shell = Some(page),
                Ok(_) => {}
                Err(mut refusal) => {
                    refusal.why += &format!(" ({file})");
                    *decision = Policy::Refuse(refusal);
                    *shell = None;
                }
            }
        }
        let rendered = policies
            .iter()
            .filter_map(|(&i, p)| matches!(p, Policy::Render(..)).then_some(i));
        let rendered: BTreeSet<usize> = rendered.collect();
        let opened = |&route: &usize| shared.openers.open(plan, Some(route), &rendered);
        let opened = rendered.iter().copied().filter(opened).collect();
        let serves = interactive.values().any(|(_, shell)| shell.is_some());
        let request = (serves || !rendered.is_empty())
            .then(|| {
                // Checks and exports admit the graph before the host binds the serving origin.
                let index = if census.check_only || config.export {
                    routing.index
                } else {
                    request_index(plan, routing.index, config.origin.as_deref())?
                };
                RequestPlan::new(index, snapshot::host().column).map_err(request_refusal)
            })
            .transpose()?;
        Ok(Self {
            request,
            policies,
            interactive,
            opened,
            routes,
            missing,
            lang: Some(
                crate::texts::document(plan, census.lang.as_deref())
                    .0
                    .to_owned(),
            ),
            scheme: census.edit_scheme,
            options: plan.facts.route_options.clone(),
            asset_urls: plan.facts.asset_urls.clone(),
            asset_dims: plan.facts.asset_dims.clone(),
            templates: plan.facts.templates.clone(),
            data_symbols: plan.facts.data_symbols,
            control_paint: census.control_paint.clone(),
            control_aliases: census.control_aliases.clone(),
            pointer: census.pointer.clone(),
            recipe,
            pages: shared,
            page_scroll: crate::page_scroll::facts(plan),
            places,
        })
    }

    fn respond<'a, R: Read>(
        &self,
        target: impl Into<Target<'a>>,
        limits: Limits,
        fetch: impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync,
        resolve: Option<&Resolve<'_>>,
        now: impl Fn() -> Instant + Sync,
        interactive: bool,
    ) -> Option<Answer> {
        let Target { url, languages } = target.into();
        let mut budget = Budget::new(limits, &now);
        budget.resolve = resolve;
        let routes = Routes::sharing(self.routes.clone());
        let missing = || Answer::document(404, self.missing.clone());
        if url.contains('#') || url.bytes().any(|b| b.is_ascii_control()) {
            return Some(Answer::error(400, "Supply the encoded path and query"));
        }
        let (canonical, redirect) = match routes.web_request(url) {
            Ok(pair) => pair,
            Err(e) if e.reason == exact_location::Reason::UnknownRoute => return Some(missing()),
            Err(e) => return Some(Answer::error(400, e.to_string())),
        };
        if let Some(status) = redirect {
            return Some(Answer::redirect(status, canonical));
        }
        let Some(route) = routes.table.matches_pattern_index(&canonical) else {
            return Some(missing());
        };
        let (policy, shell) = if interactive {
            let (policy, shell) = self.interactive.get(&route)?;
            (policy, shell.as_ref())
        } else {
            (self.policies.get(&route)?, None)
        };
        let pattern = &routes.table.routes[route].pattern;
        let (opening, atom_css) = match policy {
            Policy::Shell => return None,
            Policy::Refuse(refusal) => {
                let mut answer = Answer::refused(refusal.clone());
                self.places
                    .explain(&mut answer, pattern, true, self.lang.as_deref(), 0);
                return Some(answer);
            }
            Policy::Render(opening, _) if opening.ask_host && resolve.is_none() => return None,
            Policy::Render(opening, css) => (opening, css),
        };
        let request = self.request.as_ref().expect("admitted request route");
        let plan = request.plan();
        // The first deadline check can already need a translated page.
        let language = plan
            .resolve_languages(languages)
            .filter(|_| !languages.is_empty())
            .map(|id| plan.str(id));
        let mut failures = Vec::new();
        let result = (|| {
            budget.check(None)?;
            let mut engine = request.engine(snapshot::host()).map_err(Answer::refused)?;
            if let Some(tag) = language {
                engine
                    .try_update_host_facts(|facts| {
                        facts.preferred_languages.push(tag.to_owned());
                        Ok(())
                    })
                    .map_err(Answer::refused)?;
            }
            engine
                .open(&canonical)
                .map_err(|e| Answer::refused(e.to_string()))?;
            let mut answers = shell.map(|_| Answers::new(&self.recipe, resolve.is_some()));
            settle(
                &mut engine,
                &canonical,
                &opening.inputs,
                &mut budget,
                &fetch,
                &mut answers,
                &mut failures,
            )?;
            // A rejected request has no reply to log during settlement.
            for (name, message) in engine.failed_resources() {
                if !message.is_empty() {
                    let detail = format!("{name}: {message}");
                    if !failures.contains(&detail) {
                        failures.push(detail);
                    }
                }
            }
            let unanswered = answers.as_ref().map(|a| a.left_out.clone());
            let mut failed = None;
            let settled = request
                .project_with_failure(&engine, &unanswered.unwrap_or_default(), |name| {
                    failed = Some(name.to_owned())
                })
                .map_err(Answer::refused)?
                .ok_or_else(|| {
                    Answer::gateway(
                        502,
                        "The view did not handle a failed resource",
                        failed.as_deref(),
                    )
                })?;
            let document = match (shell, answers) {
                (Some(shell), Some(answers)) => {
                    let address = (url, canonical.as_str());
                    shell.document(
                        &self.recipe,
                        &settled,
                        &self.pages.routes,
                        address,
                        answers,
                        language,
                    )?
                }
                _ => self.document(&settled, self.opened.contains(&route), atom_css, language)?,
            };
            budget.check(None)?;
            Ok(document)
        })();
        let mut answer = result.unwrap_or_else(|response| response);
        answer.failures = failures;
        if answer.cause.is_some() {
            self.places.explain(
                &mut answer,
                pattern,
                false,
                non_base_language(plan, language).or(self.lang.as_deref()),
                now().duration_since(budget.start).as_millis(),
            );
        }
        Some(answer)
    }

    fn document(
        &self,
        settled: &exact_core_engine::DevStyleSnapshot,
        opened: bool,
        atom_css: &str,
        language: Option<&str>,
    ) -> Result<Answer, Answer> {
        let mut source = Plan::new(settled.plan());
        let _ = source.facts.view.page_scroll.set(self.page_scroll);
        source.facts.asset_dims = self.asset_dims.clone();
        source.facts.asset_urls = self.asset_urls.clone();
        source.facts.templates = self.templates.clone();
        source.facts.data_symbols = self.data_symbols;
        source.facts.route_options = self.options.clone();
        let mut census = Census::default();
        census.native = true;
        census.answered = true;
        census.edit_scheme = self.scheme;
        census.control_paint.clone_from(&self.control_paint);
        census.control_aliases.clone_from(&self.control_aliases);
        census.mode_css.clone_from(&self.recipe.mode_css);
        census.pointer.clone_from(&self.pointer);
        let mut page = projection::project_plan(
            Plan::for_projection(&source, settled.plan()),
            settled,
            None,
            &self.pages.routes,
            &mut census,
            (false, false),
        )
        .map_err(|d| Answer::refused(*d))?;
        if let Some(((site, ..), d)) = census.refusals.pop_first() {
            return Err(Answer::refused(Refusal::at(site, d)));
        }
        if page.has_inline_script
            || !page.activation.is_empty()
            || !page.request_head.html.is_empty()
        {
            return Err(Answer::refused(
                "Serve the published shell for a page that needs activation",
            ));
        }
        page.part_style.push_str(atom_css);
        page.app_head.clone_from(&self.pages.app_head);
        if crate::grouped::selected(&source) {
            page.grouped_style = crate::grouped::document_sheet(&source, settled, false, false);
        }
        let insets = projection::styles::reads_local_inset(&self.pointer.css);
        let sheets = route_documents::sheets(
            &source,
            &mut census,
            &page,
            &self.pages.fonts,
            insets,
            self.pages.control_sides,
            None,
            &source.facts.replies.icons,
        )
        .map_err(|d| Answer::refused(*d))?;
        let html = output::open_document(
            &self.pages.title,
            non_base_language(&source, language).map_or_else(
                || crate::texts::document(&source, self.lang.as_deref()),
                |tag| (tag, source.direction_in(tag) == "rtl"),
            ),
            &page,
            (census.ink_order, &sheets.root_css, self.pointer.sheets().1),
            &self.pages.viewport,
            false,
        );
        Ok(Answer::document(
            page.head.status.unwrap_or(200),
            html + pick(opened, native_route::RELOAD) + output::DOCUMENT_END,
        ))
    }
}

fn browser_source(plan: &exact_plan::Plan, resource: &exact_plan::ResourcesRow) -> bool {
    let name = plan.str(resource.source);
    crate::resource::sources::platform(plan, resource)
        || name == "exactAccount"
        || plan.fetch_named(name).is_none()
}

/// Whether the browser asks for a resource: a source of `app.ts` that is not `public`, or one whose
/// request depends on such a resource, on a package operation, or on the window or the clock of the
/// reader, or a source whose server is an argument. A guard cannot read such a resource: its
/// resources take no argument.
fn needs_browser(
    plan: &Plan,
    resource: &exact_plan::ResourcesRow,
    public: &BTreeSet<String>,
) -> bool {
    let browser_only = |row: &exact_plan::ResourcesRow| {
        let source = plan.str(row.source);
        app_read(plan, row) && !public.contains(source)
            || plan
                .fetch_named(source)
                .is_some_and(|f| plan.fetch_server(f).is_some() || plan.answers_picture(f))
    };
    if browser_only(resource) {
        return true;
    }
    let codes = if plan.module_named(plan.str(resource.source)).is_some() {
        // An open gate needs the operation now, whatever its arguments are.
        let asks = resource.gate.iter().chain(resource.each.iter());
        asks.map(|id| plan.arg(id).expr).collect()
    } else {
        crate::active::resource_inputs(plan, resource).collect()
    };
    plan.any_instruction(codes, |read| {
        crate::active::reads_resource(read.op) && {
            let row = &plan.resources[read.args[0] as usize];
            crate::resource::sources::platform(plan, row)
                || plan.module_named(plan.str(row.source)).is_some()
                || browser_only(row)
        }
    })
}

/// Whether an argument names the server of a resource. A visitor could choose an address that only
/// this server can reach, so the browser makes the request.
fn chooses_server(plan: &Plan, resource: &exact_plan::ResourcesRow) -> bool {
    (plan.fetch_named(plan.str(resource.source))).is_some_and(|f| plan.fetch_server(f).is_some())
}

enum Policy {
    Shell,
    Refuse(Refusal),
    Render(Opening, Box<str>),
}

#[derive(Default)]
struct ReadBy {
    guard: bool,
    offset: bool,
}

/// What must settle before the browser adopts the page.
#[derive(Default)]
struct Opening {
    inputs: BTreeMap<String, ReadBy>,
    /// Whether one of them is a source of `app.ts` that only the host can answer here.
    ask_host: bool,
}

/// A guard or opening offset must be known before adoption. Follow initializers as well
/// as derives and resource arguments to catch indirect reads of browser state.
fn server_inputs(
    plan: &Plan,
    mut pending: Vec<(exact_plan::Code, Option<exact_plan::ArmsId>)>,
    public: Option<&BTreeSet<String>>,
    opening: &mut Opening,
    mark: fn(&mut ReadBy),
) -> Option<()> {
    use exact_plan::{bytecode::instructions, ArgsId, Opcode, Stdlib};
    let mut seen = std::collections::HashSet::new();
    let mut fields = Vec::new();
    while let Some((code, arm)) = pending.pop() {
        if !seen.insert((code, arm)) {
            continue;
        }
        for read in instructions(plan.code(code)) {
            let read = read.ok()?;
            let id = read.args[0] as usize;
            match read.op {
                Opcode::Field => fields.push(code),
                Opcode::LoadSlot => {
                    let slot = &plan.slots[id];
                    if slot.persist {
                        return None;
                    }
                    pending.push((slot.init, slot.owner));
                }
                Opcode::LoadDerive => {
                    if let Some((def, prop)) = plan.component_prop(id as u32) {
                        for site in &plan.component_uses {
                            if site.def == def
                                && crate::regions::included(plan, site.parent, site.arm)
                            {
                                let arg = plan.arg(ArgsId(site.args.start + prop));
                                pending.push((arg.expr, plan.caller_arm(site)));
                            }
                        }
                    } else {
                        let derive = &plan.derives[id];
                        pending.push((derive.body, derive.owner));
                    }
                }
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    let (_, region) = plan.lexical_arm(arm, id)?;
                    let region = plan.region(region);
                    pending.push((region.subject, region.arm));
                }
                Opcode::Call
                    if Stdlib::from_wire(id as u8)
                        .is_some_and(|f| crate::active::reads_host(f) || f == Stdlib::Fragment) =>
                {
                    return None
                }
                op if crate::active::reads_resource(op) => {
                    let resource = &plan.resources[id];
                    if public.is_some_and(|names| needs_browser(plan, resource, names)) {
                        return None;
                    }
                    if browser_source(plan, resource) {
                        if !public.is_some_and(|names| names.contains(plan.str(resource.source))) {
                            return None;
                        }
                        opening.ask_host = true;
                    }
                    let read = opening
                        .inputs
                        .entry(plan.str(resource.name).to_owned())
                        .or_default();
                    mark(read);
                    pending.extend(
                        crate::active::resource_inputs(plan, resource).map(|expr| (expr, None)),
                    );
                }
                _ => {
                    if let Some(action) = plan.direct_call(&read) {
                        pending.push((plan.action(action).body, arm));
                    }
                }
            }
        }
    }
    if !fields.is_empty() && crate::regions::reads_entry_fragment(plan, fields) {
        return None;
    }
    Some(())
}

// Resolve the guard's dependencies and the route-name branches once, at publication.
// The request engine alone decides the guard and the branches that depend on data.
// A page with a script names the sources that its host can answer.
fn policy(plan: &Plan, routes: &RouteTables, sample: &str, config: Option<&Preparation>) -> Policy {
    let public = config.map(|c| &c.public);
    let interactive = config.is_some();
    if let Some(why) = crate::request_answers::refusal(plan).filter(|_| interactive) {
        return Policy::Refuse(why.into());
    }
    let select = || {
        plan.boot(sample).map(|runner| {
            let arms = crate::regions::selection(plan, &runner);
            (runner, arms)
        })
    };
    // A retained stack mounts covered visits too. Only the active route's name
    // can rule out an editor here. Narrow the scroll offsets separately below.
    let checked = if config.is_some_and(|c| c.export) && plan.facts.replies.editor {
        let (runner, arms) = match select() {
            Ok(pair) => pair,
            Err(d) => return Policy::Refuse(d.message.into()),
        };
        use exact_kernel_style::PropId;
        let mut selected = plan.selection();
        selected.facts.route_arms = Some(arms.clone()).into();
        for (prop, feature) in [
            (PropId::Atoms, "text fields with atoms"),
            (PropId::Markup, "live Markdown"),
        ] {
            if selected.nodes.iter().enumerate().any(|(site, node)| {
                projection::nodes::textarea(&selected, &node)
                    && projection::props::has_prop(&selected, site, prop)
                    && crate::regions::emitted_node(&selected, &node)
            }) {
                return Policy::Refuse(format!("--request-server cannot export {feature}").into());
            }
        }
        Some((runner, arms))
    } else {
        None
    };
    // The published page already shows all of it, and has nothing to fetch.
    if interactive && !crate::request_answers::has_data(plan) {
        return Policy::Shell;
    }
    // Launch includes the implicit root and every background tab. A redirect
    // can hold on its own guard before the engine commits a new URL.
    let mut predicates = Vec::new();
    if !plan.route_guards.is_empty() {
        let (router, refusal) = routes.table.launch(sample, false);
        if let Some(error) = refusal {
            return Policy::Refuse(error.message.into());
        }
        let mut pending: Vec<_> = router
            .tabs
            .iter()
            .flat_map(|tab| &tab.stack)
            .filter_map(|entry| routes.table.index_named(&entry.name))
            .collect();
        let mut visited = BTreeSet::new();
        while let Some(route) = pending.pop() {
            if !visited.insert(route) {
                continue;
            }
            // Each row already includes its ancestor guards.
            for guard in &plan.route_guards {
                if guard.route.0 as usize == route {
                    predicates.push((guard.predicate, None));
                    pending.push(guard.redirect_to.0 as usize);
                }
            }
        }
    }
    let mut opening = Opening::default();
    if server_inputs(plan, predicates, public, &mut opening, |read| {
        read.guard = true
    })
    .is_none()
    {
        return Policy::Shell;
    };
    for resource in &plan.resources {
        let settles = interactive
            && (crate::resource::sources::platform(plan, resource)
                || app_read(plan, resource)
                || plan.module_named(plan.str(resource.source)).is_some());
        if browser_source(plan, resource) && !settles {
            let source = plan.str(resource.source);
            return Policy::Refuse(Refusal::resource(
                plan.str(resource.name),
                format!("Serve the published shell for {source}()"),
            ));
        }
    }
    if !interactive && plan.resources.iter().any(|row| chooses_server(plan, &row)) {
        return Policy::Shell;
    }
    if !interactive && plan.has_pictures() {
        return Policy::Refuse(
            "Serve the published shell for a source that answers an `Image`".into(),
        );
    }
    let script = !plan.timers.is_empty() || crate::web_persist::has_persisted_slots(plan);
    if crate::admission::auth::declared(plan) || script && !interactive {
        return Policy::Refuse("Serve the published shell for client state or timers".into());
    }
    let (runner, mut arms) = match checked.map(Ok).unwrap_or_else(select) {
        Ok(pair) => pair,
        Err(d) => return Policy::Refuse(d.message.into()),
    };
    if interactive && crate::page_scroll::offset(plan) {
        if let Ok(name) = crate::regions::route_name(&runner) {
            let mut targets = crate::regions::RouteTargets::default();
            targets.observe(plan, &runner);
            arms.extend(targets.excluded(&name));
        }
    }
    let mut selected = plan.selection();
    selected.facts.route_arms = Some(arms).into();
    if !interactive {
        if let Some(site) = crate::tx_opt::cold_interactive_handler(&selected) {
            return Policy::Refuse(Refusal::at(
                format!("handler:{site}"),
                "Serve the published shell for a page with event handlers",
            ));
        }
    }
    for (site, axis, binding) in crate::page_scroll::offsets(&selected) {
        // Only an adopting session can place the window.
        let Some(config) = config else {
            return Policy::Shell;
        };
        let arm = plan.node(exact_plan::NodesId(site as u32)).arm;
        if server_inputs(
            &selected,
            vec![(binding.expr, arm)],
            public,
            &mut opening,
            |read| read.offset = true,
        )
        .is_none()
        {
            // The serving host may name fewer sources than the build allowed.
            if !config.export {
                return Policy::Shell;
            }
            let place = plan
                .places
                .and_then(|(map, app)| crate::provenance::binding(map, site, &binding, app))
                .map(|(_, at)| format!("{}:{}", at.file, at.line))
                .unwrap_or_else(|| format!("node {site}"));
            return Policy::Refuse(format!("{place} `scroll document` needs a browser value for `{}`. Use a number, initial state or a public answer for the opening offset.", axis.name()).into());
        };
    }
    let mut css = String::new();
    let replies = &plan.facts.replies;
    if !interactive && !replies.icons.is_empty() {
        let icons = crate::assets::atom_icons(&selected);
        if !icons.is_empty() {
            replies.atom_style(plan, &icons, &mut css);
        }
    }
    Policy::Render(opening, css.into_boxed_str())
}

/// Work that the engine has released: a GET, or a read of a public source.
enum Request {
    Get(Work<Capability>),
    Ask(Asked),
}

impl Request {
    fn capability(&self) -> &Capability {
        match self {
            Self::Get(work) => &work.capability,
            Self::Ask(asked) => &asked.capability,
        }
    }

    fn target(&self) -> &str {
        match self {
            Self::Get(work) => &work.target,
            Self::Ask(asked) => &asked.target,
        }
    }

    /// What names the answer among those of its resource: the URL, or the arguments as JSON.
    fn address(&self) -> &str {
        match self {
            Self::Get(work) => &work.url,
            Self::Ask(asked) => &asked.key,
        }
    }
}

fn settle<R: Read>(
    engine: &mut CoreEngine,
    canonical: &str,
    inputs: &BTreeMap<String, ReadBy>,
    budget: &mut Budget<'_>,
    fetch: &(impl Fn(Get<'_>) -> io::Result<Upstream<R>> + Sync),
    answers: &mut Option<Answers>,
    failures: &mut Vec<String>,
) -> Result<(), Answer> {
    let mut deferred: Vec<Request> = Vec::new();
    loop {
        let destination = engine.url();
        if destination != canonical {
            return Err(Answer::redirect(302, destination));
        }
        let calls = engine.take_calls();
        let mut work: Vec<_> = engine.take_work().into_iter().map(Request::Get).collect();
        if let Some(answers) = answers.as_mut() {
            work.retain(|request| !answers.needs_browser(request.target()));
            for call in calls {
                if !answers.needs_browser(&call.target) {
                    let target = call.target.clone();
                    let asked = Asked::new(engine.plan(), call)
                        .map_err(|why| Answer::refused(Refusal::resource(&target, why)))?;
                    work.push(Request::Ask(asked));
                }
            }
        } else if let Some(call) = calls.first() {
            return Err(Answer::refused(Refusal::resource(
                &call.target,
                "Serve the published shell for app calls",
            )));
        }
        deferred.retain(|w| engine.accepts_reply(w.capability()));
        work.append(&mut deferred);
        let held = engine.slot_by_name("@route_hold") == Some(&Value::Bool(true));
        if held {
            (work, deferred) = work
                .into_iter()
                .partition(|w| inputs.get(w.target()).is_some_and(|read| read.guard));
            if work.is_empty() {
                return Err(Answer::refused("The route guard has no remaining input"));
            }
        }
        if work.is_empty() {
            return Ok(());
        }
        // A guard may have redirected or closed a deferred gate. Check the surviving
        // calls before sending any part of this wave to the host.
        for request in &work {
            if let Request::Ask(asked) = request {
                if engine.plan().module_named(&asked.source).is_some() {
                    return Err(Answer::refused(Refusal::resource(
                        &asked.target,
                        public::package_refusal(&asked.source, canonical),
                    )));
                }
            }
        }
        let replies = budget.wave(engine, &work, fetch)?;
        if let Some(answers) = answers {
            answers.waves += 1;
        }
        for (request, reply) in work.iter().zip(replies) {
            if !engine.accepts_reply(request.capability()) {
                continue;
            }
            // A late offset would scroll the page after history restored it.
            let opening = inputs.get(request.target()).is_some_and(|read| read.offset);
            if let Some(answers) = answers.as_mut().filter(|_| !held && !opening) {
                if answers.leaves_out(engine, request, &reply) {
                    continue;
                }
            }
            let sent = answers
                .is_some()
                .then(|| interactive::sent(engine.plan(), request, &reply));
            deliver(engine, request, reply)?;
            let reads = engine.document.as_ref();
            if let Some(why) = reads.and_then(|reads| reads.failure.as_ref()?.message()) {
                failures.push(format!("{}: {why}", request.target()));
            }
            if let (Some(answers), Some(sent)) = (answers.as_mut(), sent) {
                answers.keep(engine, request, sent);
            }
            let destination = engine.url();
            if destination != canonical {
                return Err(Answer::redirect(302, destination));
            }
        }
    }
}

fn deliver(engine: &mut CoreEngine, request: &Request, reply: Reply) -> Result<(), Answer> {
    let reply = match (request, reply) {
        (Request::Ask(asked), Reply::Response { body, .. }) => {
            let reply = asked.reply(engine.plan(), &body);
            reply.map_err(|why| Answer::refused(Refusal::resource(&asked.target, why)))?
        }
        (_, reply) => reply,
    };
    let verdict = engine.deliver(request.capability(), reply);
    if verdict != Verdict::Accepted {
        let target = request.target();
        let why = format!("Reply to {target} refused. {verdict:?}");
        return Err(Answer::refused(Refusal::resource(target, why)));
    }
    Ok(())
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod regressions_tests;

#[cfg(test)]
#[path = "request_document_tests.rs"]
mod interactive_tests;

#[cfg(test)]
#[path = "request_public_tests.rs"]
mod public_tests;

#[cfg(test)]
#[path = "request_failures_tests.rs"]
mod failures_tests;
