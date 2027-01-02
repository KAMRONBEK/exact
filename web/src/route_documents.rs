//! Projects each route of a publication to its document. A build of
//! many routes splits them across threads. Each thread owns a plan and census.
//! Results merge in route order.

use super::*;
use crate::control_emission::pick;
use exact_plan::RenderPolicy;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

/// What every route of one publication reads.
pub(crate) struct Shared<'a> {
    pub(crate) options: &'a Build,
    pub(crate) map: &'a contract::SourceMap,
    pub(crate) app: &'a Path,
    pub(crate) routes: &'a [(String, String)],
    pub(crate) shells: &'a BTreeSet<String>,
    pub(crate) all_tabs: &'a tab_keys::Selection,
    pub(crate) control_mode_css: &'a BTreeMap<(String, usize), String>,
    pub(crate) viewport_meta: &'a Result<String, Diagnostic>,
    pub(crate) preview_head: &'a str,
    pub(crate) app_head: &'a str,
    pub(crate) fonts: &'a str,
    pub(crate) title: &'a str,
    pub(crate) pointer_local_insets: u32,
    pub(crate) edit_measure: bool,
    pub(crate) client_shell: bool,
    pub(crate) cache_session: bool,
    pub(crate) routed: bool,
    pub(crate) runtime: resource::Runtime,
    pub(crate) base_live: bool,
    pub(crate) turn_candidate: bool,
    pub(crate) development_view: bool,
    pub(crate) snapshot_data: bool,
    pub(crate) tx_split: bool,
    pub(crate) release_single_session: bool,
    pub(crate) request_regions: bool,
    pub(crate) literal_regions: bool,
    pub(crate) baked_stack: bool,
    pub(crate) control_sides: projection::styles::Sides,
    /// A check lets each document go once it knows what is wrong with it ([`drops_documents`]).
    pub(crate) drops_documents: bool,
}

/// Whether a check can let each document go before it projects the next one. The steps after the
/// projection read the documents only to publish them, except in two cases. The split of the
/// published plan can fail, and equal scripts of a release decide which page logs input. A page
/// policy reads only markup that the publisher wrote, so no app can make it fail.
pub(crate) fn drops_documents(
    plan: &plan::Plan<'_>,
    options: &Build,
    census: &census::Census,
    standalone: bool,
    snapshot: bool,
) -> bool {
    census.check_only
        && standalone
        && !snapshot
        && !census.edit_only
        // The request renderer compares its first HTML with the published documents.
        && census.prepare_requests.is_none()
        && !(census.sdui_document || census.split_regions || census.tx_split)
        && if census.data_regions {
            // Every failure of this split is one of the publisher, so only the published plan
            // needs it. A shell that the split leaves whole is emitted again in another form.
            census.unpublished && !plan.facts.route_options.client_shell
        } else {
            !crate::tx_lazy::eligible_plan(plan, options, census)
        }
}

pub(crate) type Modules = BTreeMap<String, Arc<String>>;

/// What projecting routes publishes, merged in route order.
#[derive(Default)]
pub(crate) struct Out {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) statuses: BTreeMap<String, u16>,
    pub(crate) request_keys: BTreeMap<String, tab_keys::Selection>,
    /// The documents with `variable_address`, for the request renderer.
    pub(crate) request_row_paths: BTreeSet<String>,
    pub(crate) tabs_by_document: BTreeMap<String, tab_keys::Script>,
    pub(crate) document_files: BTreeSet<String>,
    pub(crate) mask_retries: BTreeMap<String, projection::props::artwork::Retry>,
    pub(crate) route_records: Vec<native_route::RouteRecord>,
    pub(crate) readonly_sites: BTreeSet<usize>,
    pub(crate) control_needs: BTreeMap<String, control::Needs>,
    pub(crate) elements: BTreeMap<String, exact_diag::Range>,
    pub(crate) region_links: BTreeMap<String, Vec<String>>,
    /// The place of each document's script in the document.
    pub(crate) activations: BTreeMap<String, Range<usize>>,
    /// The scripts that stand outside their documents until the split moves them to modules. Most
    /// documents of a client shell have the same one. `activations` has an empty range there.
    pub(crate) modules: Modules,
    pub(crate) region_scripts: BTreeMap<String, regions::Document>,
    pub(crate) long_list_hints: BTreeMap<String, list_hint::Hint>,
    pub(crate) tx_docs: Vec<region_tx::TxDoc>,
    pub(crate) colds: BTreeMap<String, control::ColdControls>,
    /// Nodes selected by at least one independently scripted document.
    pub(crate) local_sites: Vec<bool>,
    /// The documents that can keep early presses or choices (`project_early`).
    pub(crate) early: BTreeSet<String>,
    /// Equal scripts can come from different workers. Group them before choosing shared files.
    pub(crate) development_scripts: BTreeMap<Arc<String>, Vec<String>>,
}

/// What only the sequential projection reads.
pub(crate) struct Alone<'a, 'p> {
    pub(crate) snapshot: Option<&'a snapshot::Snapshot>,
    pub(crate) without_drawing: Option<&'a plan::Plan<'p>>,
    pub(crate) readers: &'a mut markup::row::Readers,
}

// Copy only the inputs that a projection elsewhere can read: on another thread, or for a request.
// Each invocation starts with fresh caches and accumulators.
macro_rules! worker_inputs {
    ($source:ident, $($field:ident),+ $(,)?) => {{
        $(let $field = $source.$field.clone();)+
        move || Self {
            $($field: $field.clone(),)+
            ..Self::default()
        }
    }};
}
pub(crate) use worker_inputs;

pub(crate) struct Sheets {
    pub(crate) root_css: String,
    layout_css: String,
    scheme: Option<&'static str>,
}

pub(crate) fn sheets(
    plan: &plan::Plan,
    census: &mut census::Census,
    page: &projection::Page,
    fonts: &str,
    pointer_local_insets: u32,
    control_sides: projection::styles::Sides,
    file: Option<&str>,
    icons: &BTreeSet<String>,
) -> Result<Sheets, Box<Diagnostic>> {
    let root_css = if page.root_height {
        projection::styles::ROOT_CHAIN
    } else {
        pick(routes::joined(plan), "html,body{height:100%}")
    };
    let accent = crate::tint::sheet(plan, census).map_err(projection::unsupported)?;
    let whole = census.embed.is_none() && census.fragment.is_none();
    let mut sides = page.sides;
    sides |= control_sides;
    sides |= accent.sides;
    // Inside another page, system colours and materials follow that page.
    let paint_scheme =
        sides.pair || whole && sides.system && !sides.fixed || census.edit_scheme != "light dark";
    if let Some(file) = file.filter(|_| paint_scheme && census.edit_scripts.is_some()) {
        census.paired_documents.insert(file.to_owned());
    }
    let scheme = (paint_scheme || !page.grouped_style.is_empty()).then_some(census.edit_scheme);
    let mut mode_css = crate::dial::sheet(plan, census);
    mode_css.extend(census.mode_css.values().map(String::as_str));
    if let Some(file) = file.filter(|_| census.edit_scripts.is_some()) {
        // A fragment keeps its accent when a development edit replaces the page's sheet.
        let mut fixed = crate::dial::sheet(plan, census);
        // A page has the formulas of its tokens on the root, in the sheet that an edit replaces.
        let replaced = |rule: &str| whole && rule.starts_with(crate::dial::root(census));
        let rules = census.mode_css.values().map(String::as_str);
        fixed.extend(rules.filter(|rule| !replaced(rule)));
        if census.fragment.is_some() {
            fixed.push_str(&accent.css);
        }
        if !fixed.is_empty() {
            census.edit_mode_css.insert(file.to_owned(), fixed);
        }
    }
    use projection::styles::{html_css, local_insets, HtmlCss};
    let (pointer, _) = census.pointer.sheets();
    let mut layout_css =
        census.layout_defaults.css() + html_css(&mode_css, HtmlCss::StyleElement).as_ref();
    census.css_sheet.apply_doc(
        &mut layout_css,
        page.covered,
        !page.drag_style.is_empty(),
        !census.sites.is_empty(),
        census.paint.is_some(),
    );
    plan.facts.replies.style(plan, icons, &mut layout_css);
    active::events::refresh_style(plan, &mut layout_css);
    // A script can show any other control later: in another arm, or on the next route.
    let scripted = !page.activation.is_empty();
    let shown = |site: &usize| scripted || page.control_sites.contains(site);
    let rules = census.control_paint.iter().filter(|(site, _)| shown(site));
    let rules = projection::styles::shared_control_paint(rules);
    layout_css.push_str(html_css(&rules, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(pointer, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.part_style, HtmlCss::StyleElement).as_ref());
    let sheet = routes::split::sheet_selector(plan).filter(|_| whole);
    if let Some(selector) = sheet {
        layout_css.push_str(&routes::split::sheet_style(plan, selector));
    }
    layout_css.push_str(html_css(&page.animation_style, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.grouped_style, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.drag_style, HtmlCss::StyleElement).as_ref());
    let button_scheme =
        (scheme.is_none() && census.scheme_cookie.is_none()).then_some(census.edit_scheme);
    if whole && button_scheme.is_some() && page.confirmation {
        // Keep the system fallback local. A document rule would recolour the rest of the page.
        layout_css.push_str(
            r#":where(dialog[role=alertdialog][closedby=closerequest]:not([class],[style*=":"]"#,
        );
        if page.inherited_alert {
            layout_css.push_str(",[data-exact-inherit]");
        }
        layout_css.push_str(")){color-scheme:light dark}");
    }
    page.destructive_ink
        .append_css(&mut layout_css, button_scheme, page.inherited_alert);
    sizing_titles_css(plan, &mut layout_css);
    layout_css.push_str(crate::option_lines::css(plan));
    let insets = census.local_insets
        | pointer_local_insets
        | projection::styles::reads_local_inset(&page.grouped_style);
    layout_css.push_str(html_css(&accent.css, HtmlCss::StyleElement).as_ref());
    if insets != 0 {
        let selector = census.fragment.as_ref().map_or(":root", |_| ":scope");
        census.css_sheet.inline_direction |= local_insets(&mut layout_css, selector, insets, sheet);
    }
    let cover = page.covered || census.embed.is_some() && routes::joined(plan);
    let route_css = if cover && page.split_style.is_empty() {
        output::covering_css(plan)
    } else {
        &page.split_style
    };
    let ground = &page.ground.css;
    let page_css = crate::page_scroll::css(plan) + &crate::scroll_clip::css(plan);
    let mut root_css = format!(
        "{root_css}{page_css}{ground}{layout_css}{route_css}{}",
        fonts
    );
    let options = &plan.facts.route_options;
    if options.page_slide {
        root_css.extend(include_str!("route-slide.css").lines());
        if routes::slide::shared(plan) {
            root_css.extend(include_str!("route-shared.css").lines());
        }
    }
    if options.page_fade {
        root_css.extend(include_str!("route-fade.css").lines());
    }
    if options.page_motion {
        root_css.extend(include_str!("page-motion.css").lines());
    }
    if let Some(scheme) = scheme {
        output::append_scheme(&mut root_css, scheme);
    }
    Ok(Sheets {
        root_css,
        layout_css,
        scheme,
    })
}

/// A button's other titles follow its caption's text in a box with no height, so the longest
/// sets the width. They wrap only if the text may, and every space counts, so no caption is
/// wider. Generated content stays out of selection and Find, and hidden content out of the
/// accessibility tree. Layout containment keeps the button's baseline on its own title.
fn sizing_titles_css(plan: &plan::Plan<'_>, css: &mut String) {
    let titles = exact_kernel_style::PropId::TextReservation;
    if plan::has_prop(plan.bindings.iter(), titles) {
        css.push_str("[data-exact-titles]::after{content:attr(data-exact-titles);display:block;height:0;overflow:hidden;visibility:hidden;white-space:pre-wrap;text-wrap-mode:inherit;contain:layout}");
    }
}

/// Projects the documents that this build or check wants.
pub(crate) fn project_first(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    threads: usize,
    alone: Alone<'_, '_>,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    let findings = census.findings.clone();
    findings.before_documents(census, plan, shared.map, shared.app)?;
    let docs = findings.select(shared.routes, shared.drops_documents);
    let threads = threads.min(docs.len() / 4);
    if threads > 1 {
        project_parallel(shared, plan, census, &docs, threads, out)?;
    } else {
        project(shared, plan, census, &docs, alone, out)?;
    }
    if docs.len() < shared.routes.len() {
        findings.account(census, &mut out.local_sites);
    }
    if !shared.drops_documents
        || !census.image_requests.is_empty()
        || !out.early.is_empty()
        || out.colds.values().any(|cold| cold.media)
    {
        findings.require_site();
    }
    Ok(())
}

pub(crate) fn project(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    docs: &[(String, String)],
    alone: Alone<'_, '_>,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    let options = shared.options;
    let all_tabs = shared.all_tabs;
    let map = shared.map;
    let app = shared.app;
    let Alone {
        snapshot,
        without_drawing,
        readers,
    } = alone;
    let mut tab_cache = BTreeMap::new();
    let mut list_hint_cache = list_hint::Cache::default();
    let can_share_url_reader =
        census.data_regions && static_pages::has_static_pages(plan) && !routes::stateful(plan);
    // A local action can require turns on just one side of a route-name guard.
    let has_local_actions = |plan: &plan::Plan<'_>, live| {
        live && !shared.routed
            && !options.development
            && plan.router.is_some()
            && !plan.regions.is_empty()
            && active::needs_turns(plan)
            && !resource::ordinary_live(plan)
            && !bindings::lacks_direct_writer(plan)
    };
    let whole = plan;
    let whole_local_actions = has_local_actions(whole, shared.base_live);
    let selected = page_data::enabled(whole, shared)
        .then(|| page_data::Selected::new(whole, docs, shared.routes.len()));
    let pages = selected
        .as_ref()
        .map(|selected| selected.pages(whole, shared, census))
        .unwrap_or_default();
    // The different scripts in `Out::modules`.
    let mut modules: Vec<Arc<String>> = Vec::new();
    let mut last_reader: Option<(Arc<String>, Arc<String>)> = None;
    // Parameterized pages share derive values and handler facts by route shape.
    let mut split_facts = std::collections::HashMap::new();
    // A page with data of its own folds what only another page's data changes.
    let mut session_derives = std::collections::HashMap::new();
    let scrollers = if census.split_regions {
        crate::route_scroll::scroll_kinds(plan)
    } else {
        Vec::new()
    };
    let timed = || shared.edit_measure.then(edit_timing::start).flatten();
    let findings = census.findings.clone();
    let mut passed = (findings.may_retry && shared.drops_documents && shared.routes.len() > 1)
        .then(|| {
            [
                provisional::Accounted::take(census, &mut out.local_sites),
                Default::default(),
            ]
        });
    let mut failed = None;
    for (index, doc) in docs.iter().enumerate() {
        if findings.ended() {
            break;
        }
        let (url, file) = doc;
        census.refused_before = census.refused;
        OpenStage::Project(index + 1, docs.len()).report(options, census)?;
        census.css_sheet.next_doc();
        census.mode_css.clone_from(shared.control_mode_css);
        let pattern_shell = shared.shells.contains(file) || file == "404.html";
        census.defer_route_links = pattern_shell && census.shared_region_url;
        census.pattern_cover = pattern_shell || !plan.query_params.is_empty() && !url.contains('?');
        census.defer_cover = !shared.routed
            || shared.request_regions && (!shared.baked_stack || census.pattern_cover);
        census.ink_order = "";
        let previous: BTreeSet<_> = census.refusals.keys().cloned().collect();
        let starting = timed();
        let route = whole
            .route_pattern(url)
            .or_else(|| whole.route_index().fallback());
        let single = route.and_then(|route| selected.as_ref()?.single(whole, route));
        let page = single.as_ref().map(|data| data.page(whole, shared, census));
        let own = page
            .as_ref()
            .or_else(|| route.and_then(|route| pages.get(route)?.as_deref()));
        let plan = own.map_or(whole, |own| &own.plan);
        let live = own.map_or(shared.base_live, |own| own.live);
        let turn_candidate = own.map_or(shared.turn_candidate, |own| own.turn_candidate);
        let single_session = own.map_or(shared.release_single_session, |own| own.single_session);
        let local_actions =
            own.map_or(whole_local_actions, |own| has_local_actions(plan, own.live));
        // Only the booted view tells us which live styles are mounted. A style
        // in an inactive branch can still leave the page adopting rows by key.
        let ordinals = !scrollers.is_empty()
            || shared.tx_split && (pattern_shell || url_inputs::needed(plan))
            || live && resource::adopts_by_key(plan, options.development)
            || control::submit::repeated(plan);
        let language = route.and_then(|index| {
            let row = &whole.routes[index];
            if !map.language_route(whole.str(row.name)) {
                return None;
            }
            let at = whole
                .str(row.pattern)
                .split('/')
                .position(|s| s.starts_with(':'))?;
            let tag = exact_location::decode_url(url.split('/').nth(at)?, false);
            let id = whole.resolve_languages(&[tag])?;
            whole.locales.iter().find(|table| table.name == id)
        });
        let runner = match language {
            Some(table) => whole.boot_in(url, table, ordinals),
            None => whole.boot_document(url, ordinals),
        };
        crate::finish_edit(
            starting,
            "boot route",
            || json!({"route":url,"nodes":plan.nodes.len()}),
        );
        let projecting = timed();
        let mut page_icons = None;
        let mut share_url_reader = false;
        let mut undrawn = BTreeSet::new();
        let classes = census.css_sheet.enabled;
        let projected = runner
            .and_then(|mut runner| {
                if !readers.is_empty() {
                    let bake = markup::row::Bake::prepare(plan, &runner, std::mem::take(readers))
                        .map_err(projection::unsupported)?;
                    census.row_markup = Some(std::rc::Rc::new(bake));
                }
                if let Some(snapshot) = &snapshot {
                    if shared.snapshot_data {
                        admission::snapshot_data(plan, &runner, url, map, app)?;
                    }
                    runner = snapshot.settle(plan, url, census)?;
                    if shared.snapshot_data && options.development {
                        for id in 0..plan.resources.len() {
                            census.record(format!("resource {id}"), "build");
                        }
                    }
                }
                if census.data_regions {
                    census.route_targets.observe(plan, &runner);
                }
                let route_draws = drawing::route_draws(plan, &runner);
                let documents = map.language_documents();
                let proof = (!shared.client_shell
                    && (shared.routed || documents)
                    && options.fragment.is_none()
                    && census.embed.is_none()
                    && (!options.development || documents)
                    && snapshot.is_none()
                    && !window_mode::repaints(plan)
                    && !crate::page_scroll::offset(plan)
                    && !route_draws)
                    .then(|| native_route::prove(plan, map, app, url, Some(&runner)));
                census.native = proof.as_ref().is_some_and(native_route::Proof::is_static);
                if documents && !census.native {
                    return Err(diagnostic::unsupported(
                        format!("The page at {url} needs a live session and cannot use `lang=`"),
                        "Remove `lang=` or make the page static",
                    ));
                }
                census.mixed |= census.native;
                let independent = census.native || !shared.routed && !options.development;
                let drawless_page = own.map(|own| plan::Plan::new(&own.plan));
                let drawless_plan = without_drawing
                    .filter(|_| independent && !route_draws)
                    .map(|whole| drawless_page.as_ref().unwrap_or(whole));
                let document_plan = drawless_plan.unwrap_or(plan);
                census.drawings.clone_from(&document_plan.facts.drawings);
                let base_live = drawless_plan.map_or(live, |plan| {
                    shared.runtime.page_live(plan, snapshot.is_some())
                });
                let publishes_runtime = !shared.routed
                    || routes::varies(document_plan, url)
                    || native_route::shows_context(plan, url, &runner)
                    || resource::sources::platforms(plan)
                    || window_mode::repaints(plan);
                let activates = !census.native && publishes_runtime;
                let grouped = grouped::selected(document_plan);
                let can_change_route = (all_tabs.script.is_some() || grouped)
                    && plan.router.is_some()
                    && !census.native
                    && publishes_runtime
                    && base_live
                    && (regions::guarded_page(plan, &runner)
                        || (routes::input(plan) || shared.request_regions)
                            && (!shared.request_regions
                                || pattern_shell
                                || regions::continues(plan, &runner)
                                    .map_err(projection::unsupported)?));
                let route_arms = std::cell::LazyCell::new(|| regions::selection(plan, &runner));
                if independent && plan.router.is_some() && !plan.facts.replies.icons.is_empty() {
                    let mut view = plan.selection();
                    view.facts.route_arms = Some(route_arms.clone()).into();
                    page_icons = Some(assets::atom_icons(&view));
                }
                let tabs = if all_tabs.script.is_some()
                    && plan.router.is_some()
                    && (!can_change_route || shared.tx_split)
                {
                    tab_cache
                        .entry(route_arms.clone())
                        .or_insert_with_key(|arms| tab_keys::select_arms(plan, arms.clone()))
                } else {
                    all_tabs
                };
                // Sibling templates share the first installed listener. A template can install it
                // after this document has loaded.
                let shared_script = if shared.tx_split && activates {
                    all_tabs.script
                } else {
                    tabs.script
                };
                let script = tabs.script.and(shared_script);
                census.tab_keys = tabs.for_script(shared_script);
                if census.prepare_requests.is_some() && all_tabs.script.is_some() {
                    out.request_keys
                        .insert(file.clone(), census.tab_keys.clone());
                }
                if let Some(script) = script {
                    out.tabs_by_document.insert(file.clone(), script);
                }
                let mut projection_plan =
                    plan::Plan::for_projection(plan, own.map_or(runner.plan(), |own| &own.plan));
                projection_plan.facts.embed_non_doc.set(
                    census
                        .embed
                        .as_ref()
                        .is_some_and(|e| e.history != route_embed::HistoryMode::Document),
                );
                let development_view = shared.development_view
                    && !census.native
                    && census.uniform.as_ref().is_none_or(|paint| paint.routed());
                let live_page = development_view || activates && base_live;
                if live_page && !scrollers.is_empty() {
                    projection_plan.facts.scroll_keys =
                        crate::route_scroll::mounted_path_keys(plan, &runner, &scrollers);
                }
                let split = shared.tx_split && activates && base_live;
                let arms = if split || local_actions || own.is_some_and(|own| own.live) {
                    Some(route_arms.clone())
                } else {
                    (census.shared_region_url && !out.region_scripts.is_empty())
                        .then(|| regions::own_selection(plan, &runner))
                        .flatten()
                        .or_else(|| {
                            let (arms, others) = static_pages::live_route_arms(
                                plan,
                                &runner,
                                live_page,
                                options.development,
                                shared.routes,
                            )?;
                            undrawn = others;
                            Some(arms)
                        })
                };
                let own_selection = arms.is_some();
                control::admission::hand(plan, &projection_plan);
                if own_selection {
                    projection_plan.facts.route_arms = arms.into();
                    projection_plan.facts.undrawn_routes.clone_from(&undrawn);
                    projection_plan.facts.name_guards = plan.facts.name_guards.clone();
                }
                projection_plan.facts.late_popovers = plan.popover_toggles() && {
                    let mut shown = plan.selection();
                    shown.facts.route_arms = Some(route_arms.clone()).into();
                    !shown.popover_toggles()
                };
                projection_plan.facts.local_actions = local_actions;
                if local_actions || own.is_some() {
                    out.local_sites.resize(plan.nodes.len(), false);
                    for (seen, node) in out.local_sites.iter_mut().zip(plan.nodes.iter()) {
                        // The plan of one page holds no row of a node that it leaves out.
                        let holds = node.bindings.len + node.handlers.len > 0;
                        *seen |= holds && regions::emitted_node(&projection_plan, &node);
                    }
                }
                projection_plan.facts.release_single_session = single_session || split;
                let mut tx_doc = None;
                if split {
                    projection_plan.facts.tx_split = true;
                    projection_plan.facts.variable_address = shared.shells.contains(file)
                        || crate::url_inputs::in_view(&projection_plan);
                    if census.prepare_requests.is_some() && projection_plan.facts.variable_address {
                        out.request_row_paths.insert(file.clone());
                    }
                    let arms = &*route_arms;
                    let (derives, has_reactive_each, has_cold_handlers) =
                        split_facts.get(arms).cloned().unwrap_or_else(|| {
                            let facts = (
                                region_tx::constant_derives(&projection_plan, &runner),
                                tx_opt::has_reactive_each(&projection_plan),
                                tx_opt::cold_interactive_handler(&projection_plan).is_some(),
                            );
                            split_facts.insert(arms.clone(), facts.clone());
                            facts
                        });
                    projection_plan.facts.tx_constant_derives = derives;
                    tx_doc = plan
                        .route_pattern(url)
                        .or_else(|| plan.route_index().fallback())
                        .map(|index| region_tx::TxDoc {
                            url: url.clone(),
                            file: file.clone(),
                            route_name: plan.str(plan.routes[index].name).to_owned(),
                            has_inline_tabs: out.tabs_by_document.contains_key(file),
                            moves_focus: out
                                .tabs_by_document
                                .get(file)
                                .is_some_and(|script| script.keys.is_some() || script.menu),
                            has_reactive_each,
                            has_cold_handlers,
                        });
                } else if single_session && activates && base_live {
                    projection_plan.facts.tx_constant_derives = session_derives
                        .entry(own.and(route))
                        .or_insert_with(|| region_tx::constant_derives(plan, &runner))
                        .clone();
                }
                // A shared reader or view cannot rely on a document's class names.
                // Emit inline styles in both the initial markup and its patches.
                share_url_reader = can_share_url_reader && live_page;
                let share_views =
                    shared.client_shell && census.data_regions && shared.routes.len() > 1;
                census.css_sheet.enabled &= !(share_url_reader || share_views);
                let turned = std::mem::take(&mut census.local_turn);
                let mut page = projection::project_plan(
                    projection_plan,
                    &runner,
                    Some((map, app)),
                    shared.routes,
                    census,
                    (
                        live_page && !local_actions,
                        turn_candidate && (development_view || activates && snapshot.is_none()),
                    ),
                )?;
                // The app's data exempted it from the checks of a page without a script.
                if own.is_some_and(|own| !own.live) && !census.local_turn {
                    admission::admit_static(plan, map, app, census)?;
                    head::settle_hidden(plan, census);
                }
                census.local_turn |= turned;
                if !census.native && options.fragment.is_none() {
                    let requests = crate::request_answers::enabled(plan, census);
                    let shell = requests && shared.client_shell;
                    let requested = requests
                        && (plan.route_pattern(url))
                            .is_some_and(|i| plan.routes[i].render == RenderPolicy::Request);
                    page.host_head
                        .push_str(match regions::guarded_page(plan, &runner) {
                            true if requested || shell => routes::requests::GUARDED_REQUEST_HEAD,
                            true => routes::requests::GUARDED_HEAD,
                            false if shell && !plan.route_guards.is_empty() => {
                                routes::requests::GUARDED_SHELL_HEAD
                            }
                            false => "",
                        });
                }
                if census.shared_region_url && pattern_shell && page.activation_view.is_some() {
                    page.region_draft = Some(
                        regions::Draft::settled(plan, &runner).map_err(projection::unsupported)?,
                    );
                }
                if grouped {
                    let writes_router = (options.development || activates && base_live)
                        && document_plan
                            .router
                            .is_some_and(|id| active::writable(document_plan).contains(&id.0));
                    // The development surface can open any declared route in place.
                    let development_open = options.development && document_plan.router.is_some();
                    page.grouped_style = grouped::document_sheet(
                        document_plan,
                        &runner,
                        can_change_route || writes_router || development_open,
                        live_page && census.motion.leaves_copies(),
                    );
                }
                if !options.development && options.fragment.is_none() {
                    list_hint::collect_cached(
                        plan,
                        &route_arms,
                        map,
                        app,
                        file,
                        &mut list_hint_cache,
                        &mut out.long_list_hints,
                    );
                }
                Ok((page, proof, route_draws, own_selection, tx_doc))
            })
            .map_err(|mut d| {
                if file == "404.html" {
                    d.message = format!("Authored notfound route: {}", d.message);
                }
                d
            });
        census.css_sheet.enabled = classes;
        let (mut page, route_proof, route_draws, own_selection, tx_doc) = match projected {
            Ok(projected) => projected,
            Err(d) => {
                // The other documents can have mistakes of their own.
                findings.failed(&d, doc);
                census.fail_document(&mut failed, d);
                continue;
            }
        };
        let routed_paint = census.uniform.as_ref().is_some_and(|paint| paint.routed());
        if census.uniform.is_some()
            && !routed_paint
            && !page.uniform_paint
            && !census.refuses_document()
        {
            let mut finding = diagnostic::unsupported(
                "The page has no visible fill for the Web Uniform trial",
                "Include an eligible box in the page, or remove `renderer` from app.json",
            );
            finding.range = provenance::range(map, 0, app).ok();
            findings.failed(&finding, doc);
            census.fail_document(&mut failed, finding);
            continue;
        }
        crate::finish_edit(projecting, "project route", || {
            json!({
                "route":url,"scratch_html":page.html.len(),"ranges":page.elements.len(),
                "sites":census.sites.len(),"style_records":census.styles.len()
            })
        });
        let comparing = timed();
        if file == "404.html" {
            for (key, d) in &mut census.refusals {
                if !previous.contains(key) {
                    d.message = format!("Authored notfound route: {}", d.message);
                }
            }
        }
        if let Some(status) = page.head.status {
            out.statuses.insert(file.clone(), status);
        }
        let viewport = if page.viewport_activation {
            resource::sources::paint_guard(
                census.fragment.is_none(),
                page.viewport_reads
                    .as_ref()
                    .unwrap_or_else(|| plan.viewport_reads()),
                page.autofocus,
                crate::mutation::large_view(plan),
            )
            .map_err(|why| diagnostic::unsupported(why, "Preserve the platform activation guard"))?
        } else {
            String::new()
        };
        page.host_head.push_str(shared.preview_head);
        let reader = crate::live_replies::preload(plan, &page);
        page.host_head.push_str(&reader.unwrap_or_default());
        if page.turns {
            census.scripted.extend(route);
        }
        page.past_page = plan.facts.route_options.fresh.clone().unwrap_or_default();
        shared.app_head.clone_into(&mut page.app_head);
        let viewport_meta = shared.viewport_meta.as_ref().map_err(Clone::clone)?;
        if let Some(scripts) = &mut census.edit_scripts {
            scripts.route(
                file,
                [
                    &viewport,
                    viewport_meta,
                    &page.request_head.html,
                    &page.ground.script,
                    &page.shape_data,
                    page.edit_activation
                        .as_deref()
                        .unwrap_or(page.activation.as_str()),
                ],
                out.tabs_by_document.get(file).copied(),
            );
        }
        let Sheets {
            root_css,
            layout_css,
            scheme,
        } = sheets(
            plan,
            census,
            &page,
            shared.fonts,
            shared.pointer_local_insets,
            shared.control_sides,
            Some(file),
            page_icons.as_ref().unwrap_or(&plan.facts.replies.icons),
        )?;
        let (_, sizes) = census.pointer.sheets();
        let editable_sheet = census.edit_scripts.is_some() && options.fragment.is_none();
        if editable_sheet {
            census.edit_sheets.insert(file.clone(), root_css.clone());
        }
        if census.edit_only {
            crate::finish_edit(
                comparing,
                "collect script parts and viewport policy",
                || json!({"route":url}),
            );
            continue;
        }
        if let Some(retry) = page.retry_masks().filter(|_| census.embed.is_none()) {
            out.mask_retries.insert(file.clone(), retry);
        }
        findings.document(census, whole, map, app, doc)?;
        // A live picker paints the base table while the saved choice loads.
        // A scriptless sibling keeps the language declared for its static text.
        let picker = !page.activation.is_empty() && commands::selected(plan).locale;
        let lang = match language {
            Some(table) => (whole.str(table.name), table.rtl),
            None => texts::document(plan, census.lang.as_deref().filter(|_| !picker)),
        };
        // Group the finished scripts. Control hooks and launch code can differ by route.
        // A page of a data split without a module of its own can still wait for input.
        let drops = shared.drops_documents && (page.activation_module || !census.data_regions);
        if !page.activation.is_empty() && census.defer_activation() && !drops {
            out.development_scripts
                .entry(std::mem::take(&mut page.activation))
                .or_default()
                .push(file.clone());
        }
        if !viewport.is_empty() {
            page.html.insert_str(0, &viewport);
        }
        // A live URL read includes the entire slug list. Share it before retaining
        // the documents so neither memory nor published bytes grow quadratically.
        if share_url_reader && !page.activation.is_empty() {
            if last_reader
                .as_ref()
                .is_none_or(|(js, _)| js != &page.activation)
            {
                last_reader =
                    output::session_asset(&page.activation, None).map(|(path, tag, script)| {
                        out.files.entry(path).or_insert_with(|| script.to_vec());
                        (Arc::clone(&page.activation), Arc::new(tag))
                    });
            }
            if let Some((_, tag)) = &last_reader {
                page.activation = Arc::clone(tag);
            }
        }
        page.boot.widget_press = out.tabs_by_document.get(file).is_some_and(|s| s.press);
        // Resolve shared scripts alongside the documents that choose their classes.
        let module = (!drops
            && page.activation_module
            && shared.routes.len() > 1
            && (census.shell_codec.is_some() || !shared.client_shell))
            .then(|| std::mem::take(&mut page.activation));
        let mut paint_tail = String::new();
        let html = if drops {
            // `project_again` still asks whether two documents have the same script.
            let script = page.activation_module && !page.activation.is_empty();
            let digest = script.then(|| chunk_api::digest(page.activation.as_bytes()));
            page.activation = Arc::new(digest.unwrap_or_default());
            page.elements.clear();
            page.activation.to_string()
        } else if let Some(embed) = &census.embed {
            embed_build::bundle_module(plan, &page, &root_css, embed, census.app_id.as_deref())
                .map_err(projection::unsupported)?
        } else if options.fragment.is_some() {
            let mut frag_html = std::mem::take(&mut page.html);
            frag_html.push_str(&page.activation);
            embed_build::fragment_document(scheme, &layout_css, &frag_html)
        } else {
            if page.boot.split.is_some() || page.boot.cold {
                page.boot.cold &= viewport.is_empty();
                page.boot.launch = page.request_head.external;
                page.boot.pattern = pattern_shell;
                census.boots.insert(file.clone(), page.boot);
            }
            if let Some(paint) = census
                .uniform
                .as_ref()
                .filter(|_| page.uniform_paint || routed_paint && page.turns)
            {
                let (head, script) = paint.assets(&mut out.files, page.initial_uniform_owner);
                page.host_head.push_str(&head);
                if routed_paint {
                    // Keep the route's import map ahead of module scripts.
                    page.fixed_script = true;
                    paint_tail = script;
                } else {
                    page.host_head.push_str(&script);
                }
            }
            if let Some(path) = census.inspector.as_ref().and_then(|i| i.positions()) {
                page.host_head
                    .push_str(&format!(r#"<meta name="exact-sites" content="{path}">"#));
            }
            output::open_document(
                shared.title,
                lang,
                &page,
                (census.ink_order, &root_css, sizes),
                viewport_meta,
                editable_sheet,
            )
        };
        let inline = page.activation.len();
        if let Some(module) = module {
            let same = modules
                .iter()
                .find(|known| Arc::ptr_eq(known, &module) || **known == module);
            let module = same.cloned().unwrap_or_else(|| {
                modules.push(module.clone());
                module
            });
            out.modules.insert(file.clone(), module.clone());
            page.activation = module;
        }

        if !options.development && options.fragment.is_none() && snapshot.is_none() {
            let mut record = native_route::RouteRecord::new(
                url.clone(),
                file.clone(),
                route_proof,
                route_draws || page.uniform_paint,
                window_mode::enabled(plan)
                    .then_some("window mode")
                    .or_else(|| crate::dial::enabled(plan).then_some("run-time dial")),
                &page,
                !viewport.is_empty(),
            );
            record.undrawn = undrawn;
            out.route_records.push(record);
        }
        if page
            .control_hooks
            .as_ref()
            .is_some_and(|h| h.event_dispatch().is_some())
        {
            out.readonly_sites
                .extend(page.control_needs.readonly_sites());
        }
        // A page that loads its script later has a queue of its own (`tx_lazy`, `data_split`).
        // A shell keeps the page's queue, as its file runs where the inline script would.
        let whole_script = !page.activation_module
            && !census.split_regions
            && !share_url_reader
            && page.boot.split.is_none();
        if !whole_script {
            page.control_needs.early_presses = None;
        }
        if page.control_needs.early_input.is_some() || !page.control_needs.union.is_empty() {
            out.control_needs.insert(file.clone(), page.control_needs);
        }
        for (path, range) in page.elements {
            out.elements.insert(format!("{url}#{path}"), range);
        }
        if !page.region_links.is_empty() {
            out.region_links.insert(file.clone(), page.region_links);
        }
        if (page.activation_module || shared.cache_session) && !page.activation.is_empty() {
            out.activations
                .insert(file.clone(), html.len() - inline..html.len());
            if page.activation_module {
                page.cold.deferred = page.boot.startup.is_some();
                out.colds.insert(file.clone(), page.cold);
            }
        }
        if census.split_regions {
            if let Some(view) = page.activation_view {
                out.region_scripts.insert(
                    file.clone(),
                    regions::Document {
                        cold: page.cold,
                        rebind_controls: page.rebind_controls,
                        stamp_keys: page.stamp_keys,
                        window_baked: page.window_baked,
                        activation: html.len() - page.activation.len()..html.len(),
                        shape_bytes: if shared.literal_regions {
                            page.shape_data.len()
                        } else {
                            0
                        },
                        view,
                        edits: page.region_edits,
                        sites: page.region_sites,
                        covered: page.covered,
                        pattern_shell,
                        deferred_href: page.deferred_href,
                        draft: page.region_draft,
                        own_selection,
                        early_controls: page
                            .control_hooks
                            .as_ref()
                            .is_some_and(|hooks| hooks.activates_early()),
                    },
                );
            }
        }
        let release = !options.development && options.fragment.is_none() && census.embed.is_none();
        // A page that captures keys cannot move its script to a file (`tx_lazy`), whatever its
        // size.
        let keeps = !crate::events::root_capture(plan);
        let early = page.cold.pressed || page.cold.picked.is_some();
        if early && whole_script && keeps && release {
            out.early.insert(file.clone());
        }
        if page.boot.split.is_some() {
            out.tx_docs.extend(tx_doc);
        }
        if census.embed.is_none() {
            out.document_files.insert(file.clone());
        }
        let mut html = html.into_bytes();
        html.extend_from_slice(paint_tail.as_bytes());
        out.files.insert(file.clone(), html);
        if let Some([records, refused]) = &mut passed {
            let own = provisional::Accounted::take(census, &mut out.local_sites);
            let records = match census.refuses_document() {
                true => refused,
                false => records,
            };
            records.include(&own);
        }
        if drops && plan.nodes.len() > build_prepare::LARGE_PLAN {
            // The allocator would keep the most that each worker ever used.
            exact_op::memory::release();
        }
    }
    // After the documents, any refusal counts.
    census.refused_before = 0;
    if let Some(d) = failed {
        return Err(d);
    }
    if let Some([mut records, refused]) = passed {
        findings.save(&records);
        records.include(&refused);
        records.restore(census, &mut out.local_sites);
    }
    Ok(())
}

/// Projects the documents outside admission again, so that they keep early presses and choices.
/// Only the finished documents show whose script moves to a file.
pub(crate) fn project_early(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    threads: usize,
    snapshot: Option<&snapshot::Snapshot>,
    without_drawing: Option<&plan::Plan<'_>>,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    if let Some(inspector) = census.inspector.take() {
        inspector.publish(&mut out.files, std::mem::take(&mut out.development_scripts));
    }
    out.finish_styles(census);
    let mut early = std::mem::take(&mut out.early);
    let reported = |needs: &control::Needs| needs.early_presses.is_some();
    if early.is_empty() && !out.control_needs.values().any(reported) {
        return Ok(());
    }
    // A script in a file reads no log of the document.
    let documents = &out.document_files;
    let moved = crate::tx_lazy::moved(plan, shared.options, census, documents, &out.files);
    for file in &moved {
        early.remove(file);
        if let Some(needs) = out.control_needs.get_mut(file) {
            needs.early_presses = None;
        }
    }
    let routes = shared
        .routes
        .iter()
        .filter(|(_, file)| early.contains(file));
    let routes: Vec<_> = routes.cloned().collect();
    if routes.is_empty() {
        return Ok(());
    }
    census.keeps_early = true;
    census.css_sheet.resume();
    let mut again = Out::default();
    if threads > 1 {
        project_parallel(shared, plan, census, &routes, threads, &mut again)?;
    } else {
        let alone = Alone {
            snapshot,
            without_drawing,
            readers: &mut Default::default(),
        };
        project(shared, plan, census, &routes, alone, &mut again)?;
    }
    census.keeps_early = false;
    again.finish_styles(census);
    // The first projection's records of a route hold for this one.
    again.route_records.clear();
    again.tx_docs.clear();
    out.merge(again);
    Ok(())
}

/// When early media events prevent a route from sharing one script, try logging edits on
/// every page of the route. If the scripts still differ, inline scripts run before managed
/// frames load, so pages with frames can omit the recorder for them.
pub(crate) fn project_again(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    snapshot: Option<&snapshot::Snapshot>,
    without_drawing: Option<&plan::Plan<'_>>,
    files: &mut BTreeMap<String, Vec<u8>>,
    activations: &mut BTreeMap<String, Range<usize>>,
    modules: &mut Modules,
) -> Result<(), Box<Diagnostic>> {
    if !census.cold_documents.values().any(|cold| cold.media) {
        return Ok(());
    }
    let mut routes = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
    for (url, file) in shared.routes {
        let Some(cold) = census.cold_documents.get(file) else {
            continue;
        };
        let route = plan.route_pattern(url);
        let route = route.or_else(|| plan.route_index().fallback());
        let (docs, colds) = routes.entry(route).or_default();
        docs.push((url.clone(), file.clone()));
        colds.push(*cold);
    }
    for (docs, colds) in routes.into_values() {
        let agree = |files: &BTreeMap<_, Vec<u8>>,
                     activations: &BTreeMap<_, Range<usize>>,
                     modules: &Modules| {
            let mut scripts = docs.iter().map(|(_, file)| {
                let range = activations.get(file)?;
                let module = modules.get(file).map(|script| script.as_bytes());
                Some(module.unwrap_or_else(|| &files[file][range.clone()]))
            });
            let first = scripts.next().flatten();
            scripts.all(|script| script == first)
        };
        let log = |cold: &control::ColdControls| (cold.actions(), cold.choice_reader);
        // A press or a submit keeps a log of its own, which the other documents would not have.
        let logged = colds.iter().any(|cold| cold.actions())
            && !colds.iter().any(|cold| cold.press || cold.submit)
            && !colds.windows(2).all(|pair| log(&pair[0]) == log(&pair[1]));
        let choices = colds.iter().any(|cold| cold.choice_reader);
        let frames = colds.iter().any(|cold| cold.frames);
        for (logged, wanted) in [(true, logged), (false, frames)] {
            if !wanted || agree(files, activations, modules) {
                continue;
            }
            census.shared_log = logged.then_some(choices);
            census.own_scripts = !logged;
            census.css_sheet.resume();
            let alone = Alone {
                snapshot,
                without_drawing,
                readers: &mut Default::default(),
            };
            let mut out = Out::default();
            project(shared, plan, census, &docs, alone, &mut out)?;
            census.css_sheet.finalize_files(
                &out.document_files,
                &mut out.files,
                &mut out.region_scripts,
                &mut out.activations,
                &mut census.boots,
                census.shell_codec.is_none().then_some(&mut out.modules),
            );
            if agree(&out.files, &out.activations, &out.modules) == logged {
                forget_scripts(&out.files, activations, modules);
                files.extend(out.files);
                activations.extend(out.activations);
                modules.extend(out.modules);
                census.cold_documents.extend(out.colds);
            }
        }
    }
    census.shared_log = None;
    census.own_scripts = false;
    Ok(())
}

/// Only independent documents can run on different threads.
pub(crate) fn threads(
    plan: &plan::Plan<'_>,
    census: &census::Census,
    shared: &Shared<'_>,
    alone: &Alone<'_, '_>,
) -> usize {
    // The seeds that rebuild routing state count it in the publication's own cells.
    #[cfg(test)]
    if census.publication_work.rebuild_router
        || census.publication_work.rebuild_evaluation_router
        || census.publication_work.rebuild_location_table
        || census.publication_work.rebuild_view_index
        || census.scan_route_patterns
        || census.omit.is_some()
    {
        return 1;
    }
    let sequential = shared.routes.len() < 16
        || shared.edit_measure
        || shared.options.development && !census.shares_view()
        || shared.options.fragment.is_some()
        || census.embed.is_some()
        || alone.snapshot.is_some()
        || !alone.readers.is_empty()
        || census.edit_scripts.is_some()
        || census.paint.is_some()
        || census.shadow_edit.is_some()
        || census.shared_region_url
        || census.data_regions
        || plan.facts.drawings.enabled()
        || shared.viewport_meta.is_err();
    if sequential {
        return 1;
    }
    census
        .projection_workers(plan.nodes.len())
        .min(shared.routes.len() / 4)
}

/// The stack of a projection thread: Rust's 2 MiB default, or more when `RUST_MIN_STACK`
/// asks for more. A smaller request is not honoured, so the nesting a publication
/// reaches does not depend on the environment (LLP 1223.001 D1).
fn projection_stack() -> usize {
    let asked = std::env::var("RUST_MIN_STACK").ok();
    let asked = asked.and_then(|bytes| bytes.parse().ok());
    asked.unwrap_or(0).max(2 << 20)
}

/// Projects the routes on `threads` threads, each over a contiguous run of routes.
pub(crate) fn project_parallel(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    routes: &[(String, String)],
    threads: usize,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    // The first development document supplies the sites and inspector for every script.
    let first = usize::from(shared.options.development);
    let mut failed = None;
    if first != 0 {
        let mut project_run = |docs, census: &mut census::Census| {
            let alone = Alone {
                snapshot: None,
                without_drawing: None,
                readers: &mut Default::default(),
            };
            project(shared, plan, census, docs, alone, out)
        };
        if let Err(d) = project_run(&routes[..first], census) {
            census.fail_document(&mut failed, d);
        }
        if census.inspector.is_none() {
            if let Err(d) = project_run(&routes[first..], census) {
                census.fail_document(&mut failed, d);
            }
            return failed.map_or(Ok(()), Err);
        }
    }
    let routes = &routes[first..];
    let facts = plan.facts.worker();
    let (inspector, sites) = (&census.inspector, &census.sites);
    let worker_census = census.worker();
    let raw: &exact_plan::Plan = plan;
    let (expansions, moved) = (plan.expansions, plan.moved);
    let routing = plan.shared_routing();
    let checked_locations = plan
        .locations
        .expect("a publication plan checks its locations")
        .checked(plan);
    #[cfg(all(test, debug_assertions))]
    let work = &census.publication_work.routing;
    let chunk = routes.len().div_ceil(threads);
    let stack = projection_stack();
    let results = std::thread::scope(|scope| {
        let handles = routes
            .chunks(chunk)
            .map(|docs| {
                let (routing, checked_locations) = (&routing, &checked_locations);
                let (facts, worker_census) = (&facts, &worker_census);
                let worker = std::thread::Builder::new().stack_size(stack);
                let run = move || {
                    let mut plan = plan::Plan::with_facts(raw, facts());
                    plan.expansions = expansions;
                    plan.moved = moved;
                    #[cfg(all(test, debug_assertions))]
                    if let Some(work) = work {
                        plan.facts.publication_work = std::rc::Rc::new(census::PublicationWork {
                            routing: Some(work.clone()),
                            ..Default::default()
                        });
                    }
                    let router_cache = routing.router_cache();
                    plan.router_cache = Some(&router_cache);
                    plan.facts.snapshot_index = routing.index();
                    let locations = routes::CheckedLocations::checked(checked_locations.clone());
                    plan.locations = Some(&locations);
                    let mut census = worker_census();
                    census.inspector.clone_from(inspector);
                    // Each script includes only the host code that the sites need.
                    census.sites.clone_from(sites);
                    // The route workers already use the available jobs.
                    census.jobs.limit = Some(std::num::NonZeroUsize::MIN);
                    #[cfg(test)]
                    {
                        census.publication_work = plan.facts.publication_work.clone();
                    }
                    let alone = Alone {
                        snapshot: None,
                        without_drawing: None,
                        readers: &mut Default::default(),
                    };
                    let mut part = Out::default();
                    let projected = project(shared, &plan, &mut census, docs, alone, &mut part);
                    (projected, part, census.into_worker_delta())
                };
                let handle = worker.spawn_scoped(scope, run);
                handle.expect("a route projection thread starts")
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("a route projection thread panicked"))
            .collect::<Vec<_>>()
    });
    drop(worker_census);
    #[cfg(feature = "worker-counts")]
    census.jobs.record("project", results.len());
    for (index, (projected, part, delta)) in results.into_iter().enumerate() {
        census.merge_worker(delta, first + index * chunk);
        out.merge(part);
        if let Err(d) = projected {
            census.fail_document(&mut failed, d);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Before `pages` replace earlier ones. A page projected again can have no script left, as when the
/// app is refused.
fn forget_scripts(
    pages: &BTreeMap<String, Vec<u8>>,
    activations: &mut BTreeMap<String, Range<usize>>,
    modules: &mut Modules,
) {
    for file in pages.keys() {
        activations.remove(file);
        modules.remove(file);
    }
}

impl Out {
    fn finish_styles(&mut self, census: &mut census::Census) {
        census.css_sheet.finalize_files(
            &self.document_files,
            &mut self.files,
            &mut self.region_scripts,
            &mut self.activations,
            &mut census.boots,
            census.shell_codec.is_none().then_some(&mut self.modules),
        );
    }

    fn merge(&mut self, part: Self) {
        forget_scripts(&part.files, &mut self.activations, &mut self.modules);
        self.files.extend(part.files);
        self.statuses.extend(part.statuses);
        self.request_keys.extend(part.request_keys);
        self.request_row_paths.extend(part.request_row_paths);
        self.tabs_by_document.extend(part.tabs_by_document);
        self.document_files.extend(part.document_files);
        self.mask_retries.extend(part.mask_retries);
        self.route_records.extend(part.route_records);
        self.readonly_sites.extend(part.readonly_sites);
        self.control_needs.extend(part.control_needs);
        self.elements.extend(part.elements);
        self.region_links.extend(part.region_links);
        self.activations.extend(part.activations);
        self.modules.extend(part.modules);
        self.region_scripts.extend(part.region_scripts);
        self.long_list_hints.extend(part.long_list_hints);
        self.tx_docs.extend(part.tx_docs);
        self.colds.extend(part.colds);
        self.local_sites.resize(part.local_sites.len(), false);
        for (seen, selected) in self.local_sites.iter_mut().zip(part.local_sites) {
            *seen |= selected;
        }
        self.early.extend(part.early);
        for (script, documents) in part.development_scripts {
            self.development_scripts
                .entry(script)
                .or_default()
                .extend(documents);
        }
    }
}
