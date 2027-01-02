use crate::{
    control::submit,
    control_emission::{optional, pick},
    css_sheet::Hoist,
    diagnostic::{refusal, STATIC},
    events::Template,
    grouped,
    plan::Plan,
    provenance,
    regions::SiteKey,
    routes::split,
};
use exact_core_engine::{project_static_snapshot_at, DevStyleSnapshot, SsrInstanceStep, SsrNode};
use exact_diag::{Diagnostic, Range};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, NodesId, RegionKind::Each};
use exact_plan_analysis::viewport_reads::Reads;
use std::{collections::BTreeMap, path::Path};
mod cold_outlet;
mod element;
mod emit;
#[cfg(test)]
#[path = "length_writer_tests.rs"]
mod length_writer_tests;
#[path = "nodes.rs"]
pub(crate) mod nodes;
#[cfg(test)]
#[path = "nodes_tests.rs"]
mod nodes_tests;
#[cfg(test)]
pub(crate) use nodes_tests::view_value;
#[path = "painted_reads.rs"]
mod painted_reads;
#[path = "props.rs"]
pub(crate) mod props;
#[path = "state_paint.rs"]
mod state_paint;
#[path = "style_insets.rs"]
mod style_insets;
#[path = "styles.rs"]
pub(crate) mod styles;
#[cfg(test)]
#[path = "styles_tests.rs"]
mod styles_tests;
pub(crate) use crate::sanitize::escape;
use cold_outlet::{pattern_key_is_stable, ColdOutlet};
use element::{open, OpenElement};
use emit::emit;
use painted_reads::{mounted_live_style_choice, painted_viewport_reads};
#[cfg(test)]
pub(crate) use styles_tests::values as style_values;

// The input keeps its place in the parent layout unless its form is itself a split pane.
pub(crate) const SUBMIT_FORM_STYLE: &str = "display:contents";

#[derive(Default)]
pub(crate) struct Page {
    pub html: String,
    /// The elements in `html` that have a key.
    pub(crate) keyed: usize,
    pub root_mode: String,
    pub host_head: String,
    /// The script `past-page.js`, before anything that the document requests.
    pub(crate) past_page: String,
    pub app_head: String,
    pub activation: std::sync::Arc<String>,
    pub activation_view: Option<std::ops::Range<usize>>,
    /// The data split passes the document root to the route module.
    pub activation_module: bool,
    /// The script runs turns and holds every binding that the app can change. The script without turns
    /// leaves out what no action of its page writes.
    pub turns: bool,
    pub edit_activation: Option<String>,
    pub region_edits: Vec<crate::regions::Edit>,
    pub(crate) region_draft: Option<crate::regions::Draft>,
    /// Bytes of data and scripts between the rendered markup and the activation.
    pub tail: usize,
    pub request_head: crate::routes::requests::Launch,
    pub initial_read: bool,
    pub boot: crate::tx_lazy::Boot,
    pub row_helpers: String,
    pub shape_data: String,
    pub control_needs: crate::control::Needs,
    /// Present after projection has established which controls are mounted.
    pub(crate) cold_control: Option<()>,
    pub(crate) cold: crate::control::ColdControls,
    cold_unread: Vec<u32>,
    disabled_fieldset: bool,
    selected_options: std::collections::BTreeSet<u32>,
    pub(crate) inline_press: bool,
    /// The controls in this markup that have rules in `Census::control_paint`.
    pub(crate) control_sites: std::collections::BTreeSet<usize>,
    pub(crate) rebind_controls: bool,
    pub control_hooks: Option<crate::control::Hooks>,
    pub(crate) view_helpers: crate::expr::Helpers,
    pub viewport_activation: bool,
    pub(crate) has_inline_script: bool,
    /// The page holds a script that needs nothing from the app (`run_fixed`).
    pub(crate) fixed_script: bool,
    pub(crate) uniform_paint: bool,
    pub(crate) initial_uniform_owner: bool,
    pub(crate) bound_scroll: bool,
    pub(crate) press_haptic: bool,
    pub(crate) file_symbol: Option<props::artwork::Retry>,
    pub(crate) command_key: bool,
    pub(crate) window_baked: bool,
    /// At least one published component or list row still needs its instance key.
    pub(crate) stamp_keys: bool,
    /// The script takes over the elements of this document by their position under the root.
    pub(crate) adopts: bool,
    pub viewport_reads: Option<Reads>,
    pub autofocus: bool,
    pub root_height: bool,
    pub(crate) ground: crate::ground::Ground,
    pub drag_style: String,
    pub covered: bool,
    pub split_style: String,
    pub grouped_style: String,
    pub part_style: String,
    pub tooltip: bool,
    pub shortcut_blur: bool,
    dialog_popover: bool,
    popover_display: bool,
    dialog_display: bool,
    pub animation_style: String,
    pub(crate) sides: styles::Sides,
    pub media_styles: bool,
    pub destructive_ink: props::destructive::Ink,
    pub(crate) confirmation: bool,
    pub(crate) inherited_alert: bool,
    pub head: exact_plan_kernel_helpers::head::Head,
    pub hero_preloads: Vec<String>,
    /// A page that no other covers has a Markdown text or field that the reader in the browser
    /// formats.
    pub(crate) shows_live_markdown: bool,
    pub elements: BTreeMap<String, Range>,
    /// What the media events of the document's own nodes need.
    pub(crate) media: crate::media::Early,
    pub region_links: Vec<String>,
    pub(crate) deferred_href: bool,
    /// The activation resolves an href through the routing table at run time.
    pub(crate) route_href: bool,
    pub region_sites: BTreeMap<NodesId, SiteKey>,
    active: crate::active::Active,
}

impl Page {
    /// Writes a script that runs once. Adoption counts the children of the root, so the script
    /// leaves it first.
    pub(crate) fn run_once(&mut self, source: &str) {
        self.html.push_str("<script>");
        self.html.push_str(source);
        self.html
            .push_str(pick(self.adopts, "document.currentScript.remove();"));
        self.html.push_str("</script>");
        self.has_inline_script = true;
    }

    /// Writes a script that needs nothing from the app, so a page rendered for a request can hold it.
    pub(crate) fn run_fixed(&mut self, source: &str) {
        let other = self.has_inline_script;
        self.run_once(source);
        (self.has_inline_script, self.fixed_script) = (other, true);
    }

    /// The same for a script that runs before the page's elements. It leaves the root.
    pub(crate) fn open_with(&mut self, source: &str) {
        let script = format!("<script>{source}document.currentScript?.remove();</script>");
        self.html.insert_str(0, &script);
        self.fixed_script = true;
    }

    fn region_site(&mut self, site: NodesId, suffix: &str) {
        self.region_sites
            .entry(site)
            .and_modify(|key| *key = SiteKey::Repeated)
            .or_insert(if suffix.starts_with('[') {
                SiteKey::Qualified
            } else {
                SiteKey::Bare
            });
    }

    pub(crate) fn retry_masks(&self) -> Option<props::artwork::Retry> {
        if !self.inline_press && self.activation.is_empty() {
            return None;
        }
        self.file_symbol.max(self.boot.rows.file_mask)
    }

    pub(crate) fn shift_activation_view(&mut self, prefix: usize) {
        self.boot.root += prefix;
        if let Some(view) = &mut self.activation_view {
            *view = view.start + prefix..view.end + prefix;
        }
        for edit in &mut self.region_edits {
            edit.shift(0, prefix);
        }
    }
}

fn record_region_link(links: &mut Vec<String>, href: &str) {
    if href.starts_with('/') && !href.starts_with("//") {
        links.push(href.split('#').next().unwrap().into());
    }
}

struct Context<'a> {
    runner: &'a DevStyleSnapshot,
    path: String,
    row_markup: Option<&'a crate::markup::row::Bake>,
    plan: &'a Plan<'a>,
    ranges: Option<(provenance::NodeRanges<'a>, &'a Path)>,
    routes: &'a [(String, String)],
    census: &'a mut crate::census::Census,
    live: bool,
    resource_keys: bool,
    split: bool,
    split_root: Option<String>,
    outlet: ColdOutlet<'a>,
    /// The key of the one page that a document without a session draws.
    top: Option<&'a str>,
    ids: props::MountedIds,
    /// Only the finished document tells us whether startup can pause.
    pending_offsets: Vec<(usize, Opening)>,
}

enum Opening {
    Attributes(String),
    Place,
}

fn place_box(live: bool) -> String {
    // Adoption compares the request with the opening value even if the reader has moved on.
    let remember = pick(
        live,
        "n._opened={scrollLeft:left&&+left,scrollTop:top&&+top};",
    );
    format!(
        "const {{exactLeft:left,exactTop:top}}=n.dataset;{remember}\
         n.scrollTo({{top,left,behavior:'instant'}})"
    )
}

pub(crate) fn placement_script() -> String {
    let place = crate::sanitize::escape_inline_script(&place_box(true));
    format!(
        "<script>{{const s=document.currentScript,n=s.previousElementSibling;s.remove();{place}}}</script>"
    )
}

// A large document can paint while its last rows are still arriving. Place each box
// as soon as its own children are parsed, before yielding to either startup task.
fn place_before_pause(page: &mut Page, openings: Vec<(usize, Opening)>) {
    if openings.is_empty() {
        return;
    }
    let script = placement_script();
    let inserts = openings.iter().map(|(at, opening)| {
        let text = match opening {
            Opening::Attributes(attrs) => attrs,
            Opening::Place => &script,
        };
        (*at, text)
    });
    let extra: usize = inserts.clone().map(|(_, text)| text.len()).sum();
    let mut html = String::with_capacity(page.html.len() + extra);
    let mut start = 0;
    for (at, text) in inserts {
        html.push_str(&page.html[start..at]);
        html.push_str(text);
        start = at;
    }
    html.push_str(&page.html[start..]);
    page.html = html;
    page.fixed_script = true;
}

pub(crate) fn frame_region<'a>(
    plan: &'a Plan,
    arm: Option<ArmsId>,
    depth: u64,
) -> Option<&'a exact_plan::RegionsRow> {
    let (_, id) = plan.arm_path(arm).nth(depth as usize)?;
    Some(plan.region(id))
}

#[cfg(test)]
pub(crate) fn project(
    runner: &DevStyleSnapshot,
    map: &contract::SourceMap,
    app: &Path,
    routes: &[(String, String)],
    census: &mut crate::census::Census,
    live: bool,
    turn_candidate: bool,
) -> Result<Page, Box<Diagnostic>> {
    project_plan(
        Plan::new(runner.plan()),
        runner,
        Some((map, app)),
        routes,
        census,
        (live, turn_candidate),
    )
}

pub(crate) fn project_plan<'p>(
    mut plan: Plan<'p>,
    runner: &'p DevStyleSnapshot,
    sources: Option<(&'p contract::SourceMap, &'p Path)>,
    routes: &[(String, String)],
    census: &mut crate::census::Census,
    (live, turn_candidate): (bool, bool),
) -> Result<Page, Box<Diagnostic>> {
    let _theme_tables = exact_plan_kernel_helpers::bridge::hold_theme_tables(runner.plan());
    plan.idref_sources = sources.map(|(map, _)| map);
    plan.places = plan.places.or(sources);
    plan.event_fields = sources.map(|(map, _)| map.event_fields());
    plan.expansions = plan
        .expansions
        .or_else(|| sources.map(|(map, _)| map.expansions()));
    // The handler census compares this document's records with what it emits.
    census.document_handlers.clear();
    #[cfg(test)]
    census.observe_routes(&mut plan);
    plan.facts.development = census.development;
    plan.facts.shared_templates = plan.facts.tx_split || census.shared_region_url;
    plan.facts.test_hooks = census.test_hooks;
    plan.facts.drawings = census.drawings.clone();
    plan.facts.worlds = census.worlds.clone();
    plan.facts.mounted_refs = census.mounted_refs;
    plan.facts.tooltips = census.tooltips;
    plan.facts.shortcuts.clone_from(&census.shortcuts);
    plan.facts.modules = census.modules.clone();
    plan.facts.motion = census.motion.clone();
    plan.facts.media = census.media.clone();
    plan.facts.tab_keys.clone_from(&census.tab_keys);
    plan.facts.viewport_bake = plan
        .resources
        .iter()
        .filter(|row| crate::resource::sources::platform(&plan, row))
        .filter_map(|row| {
            runner.resource(plan.str(row.name)).map(|value| {
                (
                    row.name.0,
                    (
                        value.clone(),
                        !runner.resource_is_placeholder(plan.str(row.name)),
                    ),
                )
            })
        })
        .collect();
    let mut active = crate::active::Active::default();
    if turn_candidate {
        plan.facts.mounted_turn = runner
            .roots()
            .iter()
            .any(|root| mounted_live_style_choice(runner.view_node(*root).unwrap(), runner, &plan));
        plan.facts.live_length = crate::bindings::reachable_length(&plan);
        if !live && !plan.facts.local_turn() && crate::head::owns(&plan, census) {
            census.mixed |= routes.len() > 1;
            match crate::head::action_script(&plan, runner) {
                Some(script) => active = script,
                None => plan.facts.mounted_turn = true,
            }
        }
    }
    if plan.facts.local_actions {
        if plan.facts.local_turn() {
            // A live length or document head already needs the full view.
            plan.facts.route_arms = None.into();
        } else if crate::active::needs_turns(&plan) {
            plan.facts.mounted_turn = true;
        } else {
            let (map, app) = sources.expect("built routes have source ranges");
            crate::admission::admit_static(&plan, map, app, census)?;
            census.mixed = true;
        }
    }
    // Reading a style's choices lowered it before the page was known to run turns.
    plan.facts.transactional.take();
    census.local_turn |= plan.facts.local_turn();
    let live = live || plan.facts.local_turn();
    if !live
        && plan.router.is_some()
        && plan.facts.route_arms.is_none()
        && crate::press_keys::ALERT_DEFAULT.selected(&plan)
    {
        plan.facts.route_arms = Some(crate::regions::selection(&plan, runner)).into();
    }
    if live {
        crate::commands::prove_row_ids(&plan);
    }
    plan.facts.split_navigation = crate::routes::split::active(&plan, census);
    let plan = &plan;
    if census.development && census.selections.is_none() {
        let (map, app) = sources.ok_or_else(|| unsupported("Development needs source ranges"))?;
        let (sites, selections) =
            provenance::sites(plan, map, app, census.session_selection).map_err(unsupported)?;
        census.sites = sites;
        census.selections = Some(selections);
        if census.fragment.is_none() && census.embed.is_none() {
            census.inspector_documents = routes.len();
        }
    }
    let mut page = Page {
        cold_control: Some(()),
        // A full activation can use different instance keys from the route template.
        stamp_keys: !plan.facts.scroll_keys.is_empty(),
        media_styles: live,
        head: runner.head(),
        active,
        root_mode: crate::window_mode::initial(plan, runner),
        host_head: crate::commands::scheme_head(census.scheme_cookie.as_ref())
            + &crate::dial::head(plan, census).map_err(unsupported)?,
        ..Page::default()
    };
    if let Some(source) = page
        .head
        .image
        .as_deref()
        .filter(|_| crate::head::owns(plan, census))
    {
        page.head.image = Some(crate::head::image(plan, census, source));
    }
    page.cold.routed = plan.router.is_some();
    census.layout_defaults = styles::LayoutDefaults::default();
    census.editable_button_layout = false;
    census.input = false;
    census.events_multiple = false;
    census.root_height = false;
    census.local_insets = 0;
    census.sides = Default::default();
    census.unreachable_destructive.clear();
    census.mounted_shadows.clear();
    if crate::resource::sources::platforms(plan) {
        page.viewport_reads = Some(painted_viewport_reads(plan, runner));
    }
    // `innerHTML` runs no script beside a button.
    let literal_mode = if !live && census.fragment.is_none() && census.embed.is_none() {
        crate::window_mode::bare(plan)
    } else {
        None
    };
    census.literal_window = literal_mode;
    let covers = live
        && census.fragment.is_none()
        && !census.defer_cover
        && plan.router.is_some()
        && crate::routes::joined(plan);
    let split = plan.facts.split_navigation;
    if split {
        page.covered = true;
    }
    let draws_top = !split && (!live || crate::static_pages::draws_top(plan));
    let row_markup = census.row_markup.clone();
    let mut context = Context {
        resource_keys: live && crate::resource::adopts_by_key(plan, census.development),
        runner,
        path: String::new(),
        row_markup: row_markup.as_deref(),
        plan,
        ranges: sources.map(|(map, app)| (provenance::NodeRanges::new(map), app)),
        routes,
        census,
        live,
        split,
        split_root: split.then(|| split::cold_root(plan, runner)).flatten(),
        outlet: ColdOutlet::Absent,
        top: None,
        ids: props::MountedIds::default(),
        pending_offsets: Vec::new(),
    };
    for (index, root) in runner.roots().iter().enumerate() {
        let node = runner.view_node(*root).expect("A snapshot root exists");
        let key = node.props.str(PropId::NavigationKey);
        context.outlet = match key
            .filter(|_| (covers || split) && node.props.str(PropId::NavigationBack).is_some())
        {
            Some(key) if context.census.pattern_cover => {
                let site = runner.view_site(node.id);
                if site.is_some_and(|site| pattern_key_is_stable(plan, site)) {
                    ColdOutlet::Known(key)
                } else {
                    ColdOutlet::Request(site)
                }
            }
            Some(key) => ColdOutlet::Known(key),
            None => ColdOutlet::Absent,
        };
        context.top = key.filter(|_| {
            draws_top
                && node.props.str(PropId::NavigationBack).is_some()
                && crate::static_pages::finds_top(plan, runner)
        });
        let collect_links = context.census.split_regions;
        emit(
            node,
            index,
            &mut page,
            &mut context,
            collect_links,
            true,
            None,
        );
    }
    if context.census.markup_only {
        if context.census.request_placement {
            place_before_pause(&mut page, context.pending_offsets);
        }
        context.ids.check(plan, runner, context.census);
        return Ok(page);
    }
    if live
        && crate::request_answers::enabled(plan, context.census)
        && (plan.facts.route_options.client_shell
            || crate::regions::route_name(runner).is_ok_and(|name| {
                plan.routes.iter().any(|route| {
                    route.render == exact_plan::RenderPolicy::Request
                        && plan.str(route.name) == name
                })
            }))
    {
        element::request_inputs(plan, runner, &mut page, context.census);
    }
    page.cold.inert = crate::control::Inert::for_plan(plan);
    if crate::control::admission::outside(plan) {
        page.cold.leave(context.census.keeps_early);
        page.cold.reopens =
            page.cold.routed && crate::routes::reopens(plan).map_err(unsupported)?;
    } else {
        let fragment = context.census.fragment.is_some();
        page.cold.fragment = fragment;
        let facts = crate::control::Hooks::for_plan(plan, plan, false, fragment);
        page.cold.cut(plan, &facts);
    }
    page.cold.hear(plan, &mut page.media, context.census);
    context.census.media.recorded = page.cold.early.recorded;
    // A page with web sign-in is refused live or baked, so no page settled at build publishes
    // an account value without the account runtime.
    let auth = crate::admission::auth::refusal(plan, context.census, live);
    if let Some(why) = &auth {
        context.census.refuse("plan:script", why.as_ref());
    }
    page.turns = live;
    if live {
        context.census.unreachable_destructive =
            props::destructive::live(plan, runner, &mut page.destructive_ink);
        if context.census.route_launch && !plan.resources.is_empty() {
            let set = exact_plan::launch_set::LaunchSet::derive(plan);
            let keep_headers = !crate::web_keep::eligible_indices(plan, context.census).is_empty();
            let answers = crate::request_answers::enabled(plan, context.census);
            page.request_head =
                crate::routes::requests::document(plan, runner, &set, keep_headers, answers)
                    .map_err(unsupported)?;
            page.cold.launch = !page.request_head.sources.is_empty();
            page.initial_read = crate::routes::requests::initial_read(plan, runner, &set);
        }
        context.census.emitted_live = true;
        if auth.is_none() {
            let result =
                crate::activation_cache::ActivationCache::run(plan, &mut page, context.census);
            let undeclared =
                matches!(&result, Err(why) if why == crate::resource::sources::UNDECLARED);
            let mut sites = context.census.refusals.keys().map(|(site, ..)| site);
            if !undeclared || !sites.any(|site| site == "plan:resource") {
                context.census.take("plan:script", result, ());
            }
        }
        page.root_height |= context.census.root_height;
        if !context.census.refuses_document() && !page.activation.is_empty() {
            // Bind fixed route reads after the shared cache so each document gets its own visits.
            if plan.router.is_some()
                && !crate::routes::activated(plan, context.census.development)
                && plan.facts.cold_region.is_none()
            {
                let entry = crate::regions::fixed_reads(plan, runner).map_err(unsupported)?;
                if !entry.is_empty() {
                    std::sync::Arc::make_mut(&mut page.activation)
                        .insert_str(crate::expr::SCRIPT_START.len(), &entry);
                }
                page.shift_activation_view(entry.len());
            }
            crate::control::activate(plan, &mut page).map_err(unsupported)?;
            crate::markup::row::finish(context.census, &mut page);
            crate::mutation::listen_before_start(plan, &mut page);
            if crate::texts::separate(plan, context.census) {
                // Hide stale view elements until the texts arrive. A route refusal replaces
                // them with a text node directly under the body, which must remain visible.
                page.host_head.push_str(crate::texts::HIDE);
                if !page.activation_module {
                    // The split shell loads the table with its modules. An inline script awaits it.
                    std::sync::Arc::make_mut(&mut page.activation)
                        .insert_str("<script>(".len(), "async ");
                }
            }
        }
    } else if literal_mode.is_none() {
        page.activation = page
            .active
            .script(plan, page.cold, context.census)
            .map_err(unsupported)?
            .into();
    }
    // The offsets refer to the original markup, before any edits or leading scripts.
    if page.boot.paused {
        place_before_pause(&mut page, context.pending_offsets);
    }
    if page.activation.is_empty() {
        plan.facts.motion.drop_layout_marks(&mut page.html);
    }
    page.sides |= context.census.sides;
    if context.census.fragment.is_some() {
        crate::embed_build::fragment_focus(std::sync::Arc::make_mut(&mut page.activation))
            .map_err(unsupported)?;
    }
    let before = page.html.len();
    let active = !page.activation.is_empty() || page.inline_press;
    if active && live {
        submit::document(plan, &mut page, context.census, runner);
    }
    page.cold.late = page.boot.startup.is_some() || page.boot.paused;
    let pressed = optional(page.cold.queued, || {
        crate::control::large_presses::pressed(plan)
    });
    let visit = optional(page.cold.queued, || {
        crate::control::large_presses::visit(plan, runner).unwrap_or_default()
    });
    let recorder = optional(page.cold.picks.is_some(), || {
        crate::control::large_presses::recorder(plan, page.cold)
    });
    crate::control::cold_doors(
        &mut page.html,
        page.cold,
        &page.media,
        &page.cold_unread,
        &pressed,
        &visit,
        &recorder,
        active,
        page.activation_module,
        crate::control::retain_focus(plan),
        context.census.fragment.as_deref(),
    );
    // The cold doors write only scripts.
    page.has_inline_script |= page.html.len() > before;
    crate::image_decoder::publish(plan, &mut page, context.census);
    let tail = page.html.len();
    if props::fills_slider(&plan.facts.part_rules.borrow()) {
        let fragment = context.census.fragment.as_deref();
        // A routed page adopts its children by position too.
        page.adopts |= plan.router.is_some() && fragment.is_none();
        let root = crate::embed_build::script_root(fragment);
        page.run_once(&props::slider_paint(&root));
    }
    // Route templates reuse the opening document's styles, tooltip handler and disclosure listener.
    let shared = plan.facts.shared_templates;
    for (site, node) in plan.view_nodes() {
        let popover =
            || live && (props::has_prop(plan, site, PropId::Popover) || styles::dialog(plan, site));
        let here = || shared || crate::regions::emitted_node(plan, &node);
        if popover() && here() {
            page.note_popover(plan, site);
        }
        // Without a script the browser alone opens it.
        page.boot.disclosure |= active && crate::disclosure::held(plan, site) && here();
    }
    crate::tooltip::publish(plan, &mut page);
    let root = crate::embed_build::script_root(context.census.fragment.as_deref());
    // A deferred route can receive the press before its activation module arrives.
    if active && context.census.tx_split {
        if let Some(press) = crate::press_keys::held(&plan.selection(), false) {
            page.run_once(&format!("{{const r={root};{press}}}"));
        }
    }
    crate::css_sheet::speech(plan);
    crate::css_sheet::window_regions(plan);
    if let Some(script) = crate::css_sheet::anchors(plan, &root) {
        if context.census.embed.is_none() {
            // The session adopts the page's boxes by their places, so it may not find a script there.
            let leave = pick(live && !page.adopts, "document.currentScript.remove();");
            page.run_fixed(&(script + leave));
        }
    }
    let motion = &plan.facts.motion;
    let exits = motion.publish_closing(&mut page, plan, context.census);
    motion.publish_layouts(&mut page, plan, context.census);
    // Decide after the shared activation. Only a document showing a bound box
    // needs its position in place before the first gesture.
    page.boot.cold &= !page.bound_scroll;
    let waits = context.census.split_regions || context.census.data_regions;
    if page.bound_scroll && (!live || waits) {
        let place = place_box(live);
        let leave = pick(live && !page.adopts, "document.currentScript.remove();");
        page.run_fixed(&format!(
            "for(const n of ({root}).querySelectorAll('[data-exact-top],[data-exact-left]')){{{place}}}{leave}"
        ));
    }
    crate::page_scroll::publish(plan, &mut page);
    crate::scroll_start::SCRIPT.publish(plan, &mut page, context.census);
    crate::animation_start::SCRIPT.publish(plan, &mut page, context.census);
    crate::scroll_zoom::SCRIPT.publish(plan, &mut page, context.census);
    crate::image_fade::SCRIPT.publish(plan, &mut page, context.census);
    crate::orientation_lock::SCRIPT.publish(plan, &mut page, context.census);
    crate::wakelock::SCRIPT.publish(plan, &mut page, context.census);
    crate::text_fit::SCRIPT.publish(plan, &mut page, context.census);
    crate::hint_fit::SCRIPT.publish(plan, &mut page, context.census);
    let fits = crate::view_that_fits::SCRIPT.publish(plan, &mut page, context.census);
    if crate::press_keys::ALERT_DEFAULT.selected(plan) {
        crate::press_keys::ALERT_DEFAULT.publish(plan, &mut page, context.census);
    }
    crate::autofocus::publish(plan, &mut page, context.census);
    let swipes = crate::swipes::SCRIPT.publish(plan, &mut page, context.census);
    page.press_haptic = plan.facts.emitted_press_haptic.get();
    if page.press_haptic && context.census.embed.is_none() {
        crate::press_haptic::publish(&mut page, plan.session_fieldset(context.census));
    }
    if page.boot.disclosure && context.census.embed.is_none() {
        let root = crate::embed_build::script_root(context.census.fragment.as_deref());
        // The session adopts the page's boxes by their places, so it may not find a script there.
        let leave = pick(!page.adopts, "document.currentScript.remove();");
        page.run_once(&(crate::disclosure::install(&root) + leave));
    }
    page.command_key = plan.facts.command_key.get();
    if page.command_key && context.census.embed.is_none() {
        let root = context.census.fragment.as_deref().map_or_else(
            || "document.currentScript.parentElement".into(),
            crate::embed_build::fragment_root,
        );
        page.run_once(&crate::shortcuts::init(&root));
    }
    crate::shortcuts::publish(plan, &mut page);
    page.close_root();
    crate::routes::requests::join_constant_launch(&mut page, context.census);
    page.tail = page.html.len() - tail;
    if let Some((map, app)) = sources {
        page.control_needs = crate::control::needs(plan, map, app);
        if active && !context.census.development && !context.census.split_regions {
            page.control_needs.early_presses =
                crate::control::large_presses::report(plan, page.cold, map, app);
        }
    }
    page.animation_style = crate::keyframes::stylesheet(plan, exits);
    if crate::webmcp::confirms(plan) {
        styles::add_alert_rules(plan, false);
    }
    page.part_style = plan.facts.part_rules.borrow().iter().cloned().collect();
    if swipes {
        page.part_style.push_str(&crate::swipes::rules(plan));
    }
    page.part_style.push_if(fits, crate::view_that_fits::RULE);
    // Only the finished page tells us whether a hint can need ::after for a shortcut.
    for rule in plan.facts.materials.borrow().iter() {
        page.sides.system |= rule.contains("--exact-tint:light-dark(");
        if page.shortcut_blur && rule.contains("::after") {
            let blur = "[data-exact-material=progressive-blur]";
            page.part_style.push_str(&rule.replace(
                &format!("{blur}::after"),
                &format!("{blur}:not([data-tooltip-shortcut])::after,{blur}[data-tooltip-shortcut]::before"),
            ));
        } else {
            page.part_style.push_str(rule);
        }
    }
    if page.popover_display {
        page.part_style.push_str("[popover]:not(");
        page.part_style
            .push_if(page.dialog_popover, "dialog[open],");
        page.part_style
            .push_str(":popover-open){display:none!important}");
    }
    page.part_style.push_if(
        page.dialog_display,
        "dialog:not([open],:popover-open){display:none!important}",
    );
    page.part_style.push_if(
        crate::css_sheet::fixed_in_presented(plan),
        "[navigationpresentation=modal],[navigationpresentation=sheet]{will-change:transform}",
    );
    context.census.local_insets |= plan.facts.local_insets.get();
    if split {
        page.split_style = split::style_for(plan, context.census.embed.is_some());
    }
    if !context.census.refuses_document() {
        context.ids.check(plan, runner, context.census);
    }
    Ok(page)
}

fn property_owner(runner: &DevStyleSnapshot, site: NodesId, id: PropId) -> String {
    let binding = runner.plan().node(site).bindings.iter().find(|b| {
        let b = runner.plan().binding(*b);
        b.kind == exact_plan::BindingKind::Prop && b.id == id as u16
    });
    binding.map_or_else(
        || format!("node:{}", site.0),
        |b| format!("binding:{}", b.0),
    )
}

pub(crate) fn unsupported(message: impl Into<String>) -> Diagnostic {
    refusal(
        STATIC,
        message,
        "Remove the named feature, or add its static projection to the element table",
    )
}

/// A pressable is the platform's button without its look (LLP 1172.023.000 §1).
pub(crate) const RESET: &str = "background:none;border:0;padding:0;font:inherit;color:inherit;";

pub(crate) use styles::{node_styles as styles, STYLES};

pub(crate) fn boot(
    plan: exact_plan::Plan,
    route: &str,
) -> Result<DevStyleSnapshot, Box<Diagnostic>> {
    project_static_snapshot_at(&plan, route, None, &[])
        .map_err(|e| unsupported(format!("Static settlement failed: {e}")).into())
}

pub(crate) use nodes::heading_tag;
