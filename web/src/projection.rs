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
mod emit;
#[cfg(test)]
#[path = "length_writer_tests.rs"]
mod length_writer_tests;
#[path = "nodes.rs"]
pub(crate) mod nodes;
#[cfg(test)]
#[path = "nodes_tests.rs"]
mod nodes_tests;
#[path = "painted_reads.rs"]
mod painted_reads;
#[path = "props.rs"]
pub(crate) mod props;
#[path = "styles.rs"]
pub(crate) mod styles;
#[cfg(test)]
#[path = "styles_tests.rs"]
mod styles_tests;
pub(crate) use crate::sanitize::escape;
use cold_outlet::{pattern_key_is_stable, ColdOutlet};
use emit::emit;
use painted_reads::{mounted_live_style_choice, painted_viewport_reads};

// The input keeps its place in the parent layout unless its form is itself a split pane.
pub(crate) const SUBMIT_FORM_STYLE: &str = "display:contents";

#[derive(Default)]
pub(crate) struct Page {
    pub html: String,
    pub root_mode: String,
    pub host_head: String,
    pub app_head: String,
    pub activation: String,
    pub activation_view: Option<std::ops::Range<usize>>,
    /// The data split passes the document root to the route module.
    pub activation_module: bool,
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
    pub(crate) press_haptic: bool,
    pub(crate) file_symbol: bool,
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
    pub paired_paint: bool,
    pub media_styles: bool,
    pub destructive_ink: props::destructive::Ink,
    pub head: exact_plan_kernel_helpers::head::Head,
    pub hero_preloads: Vec<String>,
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

    pub(crate) fn retry_masks(&self) -> bool {
        (self.inline_press || !self.activation.is_empty())
            && (self.file_symbol || self.boot.rows.file_mask)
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
    ids: props::MountedIds,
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
    sources: Option<(&'p contract::SourceMap, &Path)>,
    routes: &[(String, String)],
    census: &mut crate::census::Census,
    (live, turn_candidate): (bool, bool),
) -> Result<Page, Box<Diagnostic>> {
    let _theme_tables = exact_plan_kernel_helpers::bridge::hold_theme_tables(runner.plan());
    plan.idref_sources = sources.map(|(map, _)| map);
    plan.event_fields = sources.map(|(map, _)| map.event_fields());
    plan.expansions = sources.map(|(map, _)| map.expansions());
    // The handler census compares this document's records with what it emits.
    census.document_handlers.clear();
    #[cfg(test)]
    census.observe_routes(&mut plan);
    plan.facts.development = census.development;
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
            plan.facts.route_arms = None;
        } else if crate::active::needs_turns(&plan) {
            plan.facts.mounted_turn = true;
        } else {
            let (map, app) = sources.expect("built routes have source ranges");
            crate::admission::admit_static(&plan, map, app, census)?;
            census.mixed = true;
        }
    }
    census.local_turn |= plan.facts.local_turn();
    let live = live || plan.facts.local_turn();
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
        host_head: crate::commands::scheme_head(census.scheme_cookie.as_ref()),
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
    census.paired_paint = false;
    census.unreachable_destructive.clear();
    census.mounted_shadows.clear();
    if crate::resource::sources::platforms(plan) {
        page.viewport_reads = Some(painted_viewport_reads(plan, runner));
    }
    let literal_mode = if !live && census.fragment.is_none() {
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
        ids: props::MountedIds::default(),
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
    if crate::control::admission::outside(plan) {
        page.cold.leave(context.census.large);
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
    if let Some(why) = auth {
        context.census.refuse("plan:script", why);
    }
    if live {
        context.census.unreachable_destructive =
            props::destructive::live(plan, runner, &mut page.destructive_ink);
        if context.census.route_launch && !plan.resources.is_empty() {
            let set = exact_plan::launch_set::LaunchSet::derive(plan);
            let keep_headers = !crate::web_keep::eligible_indices(plan, context.census).is_empty();
            page.request_head = crate::routes::requests::document(plan, runner, &set, keep_headers)
                .map_err(unsupported)?;
            page.initial_read = crate::routes::requests::initial_read(plan, runner, &set);
        }
        if !context.census.emitted_live || context.census.refusals.is_empty() {
            context.census.emitted_live = true;
            if auth.is_none() {
                let result =
                    crate::activation_cache::ActivationCache::run(plan, &mut page, context.census);
                context.census.take("plan:script", result, ());
            }
        }
        page.root_height |= context.census.root_height;
        page.paired_paint |= context.census.paired_paint;
        if context.census.refusals.is_empty() && !page.activation.is_empty() {
            // Bind fixed route reads after the shared cache so each document gets its own visits.
            if plan.router.is_some()
                && !crate::routes::activated(plan, context.census.development)
                && plan.facts.cold_region.is_none()
            {
                let entry = crate::regions::fixed_reads(plan, runner).map_err(unsupported)?;
                page.activation
                    .insert_str(crate::expr::SCRIPT_START.len(), &entry);
                page.shift_activation_view(entry.len());
            }
            crate::control::activate(plan, &mut page).map_err(unsupported)?;
            crate::markup::row::finish(context.census, &mut page);
        }
    } else if literal_mode.is_none() {
        page.activation = page
            .active
            .script(plan, page.cold, context.census)
            .map_err(unsupported)?;
    }
    if context.census.fragment.is_some() {
        crate::embed_build::fragment_focus(&mut page.activation).map_err(unsupported)?;
    }
    let before = page.html.len();
    let active = !page.activation.is_empty() || page.inline_press;
    if active && live {
        submit::document(plan, &mut page, context.census, runner);
    }
    let pressed = optional(page.cold.queued, || {
        crate::control::large_presses::pressed(plan)
    });
    crate::control::cold_doors(
        &mut page.html,
        page.cold,
        &page.media,
        &page.cold_unread,
        &pressed,
        active,
        page.activation_module,
        crate::control::retain_focus(plan),
        context.census.fragment.as_deref(),
    );
    // The cold doors write only scripts.
    page.has_inline_script |= page.html.len() > before;
    let tail = page.html.len();
    if props::fills_slider(&plan.facts.part_rules.borrow()) {
        let fragment = context.census.fragment.as_deref();
        // A routed page adopts its children by position too.
        page.adopts |= plan.router.is_some() && fragment.is_none();
        let root = crate::embed_build::script_root(fragment);
        page.run_once(&props::slider_paint(&root));
    }
    // Route templates reuse the opening document's styles and tooltip handler.
    if live {
        let shared = plan.facts.tx_split || context.census.shared_region_url;
        for (site, node) in plan.view_nodes() {
            if (props::has_prop(plan, site, PropId::Popover) || styles::dialog(plan, site))
                && (shared || crate::regions::emitted_node(plan, &node))
            {
                page.note_popover(plan, site);
            }
        }
    }
    crate::tooltip::publish(plan, &mut page);
    let motion = &plan.facts.motion;
    let exits = motion.publish_closing(&mut page, plan, context.census);
    crate::page_scroll::publish(plan, &mut page);
    page.press_haptic = plan.facts.emitted_press_haptic.get();
    if page.press_haptic && context.census.embed.is_none() {
        crate::press_haptic::publish(&mut page, plan.session_fieldset(context.census));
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
    if !context.census.defer_activation() {
        page.html.push_str(&page.activation);
    }
    if let Some((map, app)) = sources {
        page.control_needs = crate::control::needs(plan, map, app);
        if active && !context.census.development && !context.census.split_regions {
            page.control_needs.early_presses =
                crate::control::large_presses::report(plan, page.cold, map, app);
        }
    }
    page.animation_style = crate::keyframes::stylesheet(plan, exits);
    page.part_style = plan.facts.part_rules.borrow().iter().cloned().collect();
    // Only the finished page tells us whether a hint can need ::after for a shortcut.
    for rule in plan.facts.materials.borrow().iter() {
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
    if context.census.refusals.is_empty() {
        context.ids.check(runner, context.census);
    }
    Ok(page)
}

// Keep attribute and style projection off the stack while visiting descendants.
struct OpenElement {
    close: String,
    collect_links: bool,
    interactive: bool,
    label: bool,
    saved_preloads: Option<usize>,
    literal_press: Option<String>,
    enabled: bool,
    window: Option<crate::list_window::Window>,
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

fn open(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    mut collect_links: bool,
    mut interactive: bool,
    position: Option<(crate::list_window::Widget, usize, usize)>,
) -> Result<Option<OpenElement>, Box<Diagnostic>> {
    let runner = context.runner;
    let Context {
        runner: _,
        resource_keys,
        path,
        row_markup,
        plan,
        ranges,
        routes,
        census,
        live,
        split,
        split_root,
        outlet,
        ids,
    } = context;
    let site = runner.view_site(node.id).ok_or_else(|| {
        if node.props.str(PropId::ListItemKey).is_some() {
            refusal(
                STATIC,
                "A windowed list row needs its live web projection",
                "Remove virtualized=true to render this as an ordinary list",
            )
        } else {
            unsupported("A node lacks its plan site")
        }
    })?;
    if node.is_root {
        page.open_root(plan, site, &node, *live, runner, census)?;
    }
    if !*live
        && !*split
        && node.props.str(PropId::NavigationKey).is_some()
        && runner.inactive(node.id)
    {
        return Ok(None);
    }
    let authored = plan.node(site);
    let at = site.0 as usize;
    if !*live && (node.props.contains(PropId::Popover) || styles::dialog(plan, at)) {
        page.note_popover(plan, at);
    }
    if census.native {
        for key in crate::census::sites(&authored) {
            if !census.drops(&key) {
                census.record(key, "markup");
            }
        }
    }
    let occurrences = || runner.view_occurrences(node.id);
    let suffix = if plan.facts.variable_address || plan.facts.scroll_keys.contains(&node.id) {
        escape(&crate::component_factories::qualified_path(
            plan,
            occurrences(),
        ))
    } else if *resource_keys {
        escape(&crate::resource::row_suffix(
            plan,
            String::new(),
            occurrences(),
        ))
    } else {
        // The documents of a development app with routes and keyed content all remove the script
        // before they count rows, so the scripts stay equal and can share one file.
        let alike = plan.facts.development && plan.router.is_some();
        let any = || !plan.component_uses.is_empty() || plan.regions.iter().any(|r| r.kind == Each);
        page.stamp_keys |= *live && (alike && any() || occurrences().next().is_some());
        String::new()
    };
    let live_key = |prefix: char| {
        live.then(|| format!(" data-k=\"{prefix}{}{suffix}\"", site.0))
            .unwrap_or_default()
    };
    // The outlet adopts visits as direct children. A window rail would be
    // adopted as the first visit and leave its old row inside the new one.
    let cold_mount = *live
        && node.node_type == NodeType::List
        && node.props.bool(PropId::Virtualized) == Some(true)
        && !crate::list_window::visit_list(plan, site);
    let window = (cold_mount || census.native && node.node_type == NodeType::List)
        .then(|| crate::list_window::pitch(plan, site))
        .flatten()
        .filter(|w| *live || w.complete(runner.collection(node.id)));
    if cold_mount && window.is_none() && !(*split && split::pane(plan, site.0 as usize)) {
        if census.split_regions {
            page.region_site(site, &suffix);
        }
        page.html.push_str(&format!("<div{}></div>", live_key('n')));
        return Ok(None);
    }
    let range = ranges
        .as_mut()
        .map(|(ranges, app)| ranges.range(site.0 as usize, app))
        .transpose()
        .map_err(unsupported)?;
    let at = |mut d: Diagnostic| {
        d.range.clone_from(&range);
        d
    };
    let needs = |e| at(unsupported(format!("Node {} needs {e}", site.0)));
    if node.node_type == NodeType::Head {
        for (id, value) in node.props.iter() {
            crate::head::validate(id, value.as_str()).map_err(|why| at(unsupported(why)))?;
            if id == PropId::HeadImage {
                let source = value.as_str().unwrap_or_default();
                if let Some(refusal) = crate::head::unaddressed(plan, census, source) {
                    census.record_refusal(format!("node:{}", site.0), at(refusal));
                }
                if let Some(path) = crate::assets::image_paths::request(plan, value.as_str()) {
                    census.image_requests.insert((path, site.0 as usize));
                }
            }
        }
        if !*live {
            for id in authored.bindings.iter() {
                if !page.active.bound(site, plan.binding(id).id) {
                    census.record(format!("binding {}", id.0), "markup");
                }
            }
        }
        return Ok(None);
    }
    let drawing = plan.facts.drawings.admits(plan, &authored);
    let world = plan.facts.worlds.admits(plan, &authored);
    let native_view = plan.facts.modules.view_tag(plan, &authored);
    let kind = if drawing || world || native_view.is_some() {
        NodeType::View
    } else {
        node.node_type
    };
    let (tag, namespace) = if crate::preview::managed(plan, &authored) {
        ("exact-preview", nodes::HTML)
    } else if kind == NodeType::Image
        && node
            .props
            .str(PropId::ImageSource)
            .is_some_and(|source| plan.facts.templates.contains_key(source))
    {
        ("svg", nodes::SVG)
    } else if let Some(custom_tag) = native_view {
        (custom_tag, nodes::HTML)
    } else {
        nodes::element(kind, node.props).map_err(needs)?
    };
    let tag = match node.is_inline_run() {
        true => nodes::inline_run(tag, node.props.str(PropId::Href).is_some()),
        false => tag,
    };
    let row = row_markup
        .map(|bake| {
            bake.content(
                site.0 as usize,
                node.props.str(PropId::Text).unwrap_or_default(),
            )
        })
        .transpose()
        .map_err(unsupported)?
        .flatten();
    let constant = if row.is_none() {
        crate::static_pages::project_node_markup(
            plan,
            site.0 as usize,
            node.props.str(PropId::Text).unwrap_or_default(),
            *live,
            *row_markup,
        )?
    } else {
        None
    };
    let heading = heading_tag(node.props).map_err(|e| at(unsupported(e)))?;
    let tag = heading.as_deref().unwrap_or(tag);
    if tag == "button" && node.props.bool(PropId::Destructive) == Some(true) {
        page.destructive_ink.include(plan, site.0 as usize);
    }
    let pressable = node.node_type == NodeType::Pressable && tag == "button";
    interactive &= node.props.bool(PropId::Inert) != Some(true);
    let enabled = interactive
        && node.props.bool(PropId::Disabled) != Some(true)
        && !(page.disabled_fieldset && matches!(tag, "input" | "textarea" | "select" | "button"));
    let kind = crate::control::row_kind(plan, site.0 as usize, &authored);
    let handles = |event| plan.events(&authored).any(|kind| kind == event);
    page.media.hear(plan, &authored, node.props, census);
    let reader = handles(exact_plan::EventKind::Input) || handles(exact_plan::EventKind::Change);
    let text_reader = kind == 2 && matches!(tag, "input" | "textarea") && reader;
    if plan.router.is_some()
        && enabled
        && kind == 1
        && !reader
        && nodes::bound_value(plan, &authored)
    {
        page.cold.unread = true;
        page.cold_unread.push(site.0);
    }
    page.cold.choice_reader |= enabled && kind == 1 && reader;
    page.cold.select_reader |= enabled && kind == 1 && reader && tag == "select";
    page.cold.checked_reader |= enabled
        && kind == 1
        && reader
        && node
            .props
            .str(PropId::Type)
            .is_some_and(|kind| matches!(kind, "checkbox" | "switch"));
    page.cold.calendar_reader |= enabled
        && kind == 1
        && reader
        && matches!(
            node.props.str(PropId::Type),
            Some("date" | "time" | "datetime-local")
        );
    page.cold.range_reader |=
        enabled && kind == 1 && reader && node.props.str(PropId::Type) == Some("range");
    page.cold.mounted_reader |= text_reader;
    page.cold.reader |= enabled && text_reader;
    let control_press = plan.router.is_some() && kind == 1;
    let records_press =
        enabled && (tag == "button" || control_press) && handles(exact_plan::EventKind::Press);
    page.cold.press |= records_press;
    page.cold.control_press |= records_press && control_press;
    page.cold.pressed |= records_press
        && !census.split_regions
        && census.literal_window.is_none()
        && crate::control::admission::outside(plan)
        && crate::control::large_presses::presses(plan)
            .kept
            .contains(&(site.0 as usize));
    let reset = optional(pressable, || props::pressable_reset(plan, site.0 as usize));
    let default_css =
        nodes::default_css(node.node_type, tag, node.style.mask.has(StyleId::OverflowY));
    let img_auto = crate::img_dims::auto_css(plan, site.0 as usize, tag);
    let fixed = crate::css_sheet::fixed_context(plan, site);
    let prefix = format!("{fixed}{reset}{default_css}{img_auto}");
    let (excluded, hoist) = if census.development {
        (std::collections::BTreeSet::new(), Hoist::None)
    } else {
        crate::css_sheet::class_split(plan, site.0 as usize, tag, &census.pointer)
    };
    // A static route has no activation that could remount a row in a different document.
    let share = (census.native && census.css_sheet.enabled)
        || crate::css_sheet::can_share_class(plan, site, census);
    let split_prefix = share && hoist == Hoist::Prefix;
    let share_mode = *live
        && share
        && hoist != Hoist::None
        && !excluded.is_empty()
        && crate::mode::retained(plan)
        && crate::mode::folded(plan, site).is_none();
    let label = live
        .then(|| crate::resource::range_rows::plain_label(plan, site, tag))
        .flatten();
    let (body_css, dyn_css) = styles(
        &node,
        label.is_some_and(|l| l.native_display),
        site.0,
        plan,
        census,
        (census.literal_window.is_some() || share_mode).then_some(runner),
        if split_prefix { Some(&excluded) } else { None },
    );
    let (css, prefix_split) = if census.development {
        (format!("{prefix}{body_css}"), None)
    } else if split_prefix {
        let static_css = crate::css_sheet::normalize_css(&prefix, &body_css, &excluded);
        if !static_css.is_empty() {
            (String::new(), Some((static_css, dyn_css)))
        } else {
            (dyn_css, None)
        }
    } else {
        (
            crate::css_sheet::normalize_css(&prefix, &body_css, &excluded),
            None,
        )
    };
    page.autofocus |= node.props.bool(PropId::Autofocus) == Some(true);
    page.paired_paint |= node
        .style
        .mask
        .iter()
        .any(|id| styles::paired_value(node.style.get(id)));
    if *live && !page.paired_paint && crate::bindings::styles::has_live_shadow(plan, site) {
        census.mounted_shadows.insert(site.0 as usize);
    }
    if *live && matches!(node.node_type, NodeType::Control | NodeType::TextInput) && kind != 0 {
        page.cold.mounted = true;
        page.cold.discrete |= kind == 1;
    }
    let mut custom = String::new();
    let mut row_id = String::new();
    if *live && census.split_regions {
        page.region_site(site, &suffix);
    }
    let mut attrs = live_key('n') + if pressable { " type=\"button\"" } else { "" };
    let part = grouped::part(plan, site.0 as usize);
    let part = part.html(plan, runner, node, site.0 as usize, &mut attrs);
    if styles::svg_region(node.node_type) {
        for id in node
            .style
            .mask
            .iter()
            .filter(|&id| styles::region_length(id))
        {
            let value = styles::region_value(tag, node.style, id, plan).map_err(needs)?;
            attrs.push_str(&format!(" {}=\"{}\"", styles::css_name(id), escape(&value)));
        }
    }
    if *live && crate::mode::has_pin(plan, site) && crate::mode::folded(plan, site).is_none() {
        let tuple = crate::mode::words(plan, runner.view_tuple_at(node.id)).join(" ");
        attrs.push_str(&format!(" data-exact-mode=\"{}\"", escape(&tuple)));
    }
    let role = node.props.str(PropId::AccessibilityRole);
    nodes::input_attributes(plan, site, tag, role, |name, value| {
        attrs.push_str(&format!(r#" {name}="{value}""#));
    });
    if census.control_paint.contains_key(&(site.0 as usize)) {
        page.control_sites.insert(site.0 as usize);
        attrs.push_str(&format!(" data-exact-control=\"{}\"", site.0));
    }
    let exit = &node.style.rare.exit_animation;
    if let Some(exit) = plan.facts.motion.closing_exit(site.0 as usize, exit) {
        attrs.push_str(&format!(" data-exact-exit=\"{exit}\""));
    }
    if let Some((name, paint)) = census.pointer.marker(site.0) {
        page.paired_paint |= paint.paired;
        page.media_styles = true;
        attrs.push_str(&format!(" {name}=\"{}\"", site.0));
    }
    if let Some(name) = plan.facts.tab_keys.marker(site.0) {
        attrs.push_str(&format!(" {name}=\"\""));
    }
    let mask = node.style.mask.union(node.style.written);
    if let Some(m) = census.layout_marker(plan, site, tag, heading.is_some(), pressable, mask) {
        attrs.push_str(&format!(" data-exact-layout=\"{m}\""));
    }
    if authored
        .handlers
        .iter()
        .any(|id| plan.reads_mouse_offsets(&plan.handler(id)))
    {
        attrs.push_str(" data-exact-point");
        page.cold.press_point |= records_press;
    }
    if records_press && control_press && !crate::control::admission::outside(plan) {
        crate::control::admission::writer();
        attrs.push_str(" data-control-press");
    }
    if let Some(slot) = crate::control::gesture_values::slots(plan).get(&(site.0 as usize)) {
        page.cold.gesture_values = true;
        attrs.push_str(&format!(" data-gesture-slot=\"{slot}\""));
    }
    if *live && text_reader && crate::web_persist::persisted_field(plan, census, site.0 as usize) {
        page.cold.persisted_text = true;
        attrs.push_str(" data-exact-persist");
    }
    attrs.push_if(
        crate::control::readonly(plan, site.0 as usize, &authored),
        " readonly",
    );
    // Adoption by position keeps the published attributes on the upgraded field.
    attrs.push_if(
        plan.facts.replies.handle_sites.contains(&(site.0 as usize))
            && node.props.str(PropId::Atoms).is_none(),
        " data-exact-editor",
    );
    let stepped_range = props::stepped_range(plan, site.0 as usize);
    if stepped_range {
        attrs.push_str(&format!(
            " min=\"{}\"",
            exact_kernel_style::Range::of(node.props).min
        ));
    }
    if *split && namespace == nodes::HTML && crate::resource::navigation_shell(plan, site) {
        let top = split::cold_shell_top(plan, runner, &node, |site, key| {
            outlet.covers(plan, site, Some(key), census.pattern_cover)
        });
        attrs.push_str(&format!(r#" data-route-top="{top}""#));
        if !top {
            collect_links = false;
            if node.props.bool(PropId::Inert) != Some(true) {
                interactive = false;
                attrs.push_str(" inert");
            }
        }
    }
    let implicit_role = match (node.node_type, tag) {
        (NodeType::TextInput, _) => Some("textbox"),
        (NodeType::Pressable, _) => Some(if pressable { "button" } else { "link" }),
        (NodeType::Control, "progress") => Some("progressbar"),
        (NodeType::Control, "select") => Some(nodes::SELECT_ROLE),
        (NodeType::Control, _) => Some("button"),
        _ => None,
    };
    let inline_symbol = node.node_type == NodeType::Image && tag == "svg";
    let decorative =
        inline_symbol && props::artwork::symbol_control(plan, site).initial(runner, node);
    if node.node_type == NodeType::Image {
        census.record_image(site.0 as usize, decorative);
    }
    let mut symbol = None;
    let mut region_link = None;
    let mut img_src_at = None;
    let form = crate::active::events::form(plan, &authored);
    let mut form_attrs = (form && *split && !plan.route_splits.is_empty()).then(String::new);
    let visit = split
        .then(|| split::cold_visit_key(plan, runner, &node, site))
        .flatten();
    let implied = visit
        .as_ref()
        .filter(|_| node.props.str(PropId::NavigationKey).is_none())
        .map(|key| (PropId::NavigationKey, key));
    for (id, value) in node.props.iter().chain(implied) {
        let key = format!("property {}:{}", site.0, id.name());
        census.want(key.clone());
        if census.drops(&key) {
            continue;
        }
        let mut attribute = || {
            props::attribute_at(plan, runner, node, id, value, (tag, namespace), ids).map_err(needs)
        };
        let result = (|| -> Result<(), Box<Diagnostic>> {
            match id {
                PropId::Dataset => {
                    let fields = crate::expr::dataset::attributes(Some(plan), value, &mut custom)
                        .map_err(needs)?;
                    if !custom.is_empty() {
                        census.local_insets |= styles::reads_local_inset(&custom);
                    }
                    attrs.push_str(&fields);
                }
                PropId::ImageSource if inline_symbol => {
                    let art =
                        props::symbol(plan, value.as_str().unwrap_or_default()).map_err(needs)?;
                    attrs.push_str(&art.attributes(plan, site.0 as usize, decorative, node));
                    page.file_symbol |= art.mask.is_some();
                    symbol = Some(art);
                }
                PropId::Min if stepped_range => {}
                PropId::NativeViewModuleName | PropId::NativeViewProps if native_view.is_some() => {
                }
                PropId::AccessibilityRole
                    if part.role.is_some()
                        || part.wrapper.is_some() && value.as_str() == Some("listitem") => {}
                PropId::AccessibilityRole
                    if implicit_role.is_some() && value.as_str() == implicit_role => {}
                PropId::Text
                    if matches!(
                        node.node_type,
                        NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
                    ) => {}
                PropId::NavigationKey if namespace == nodes::HTML => {
                    let key = value.as_str();
                    let id = visit.as_ref().and_then(|v| v.as_str());
                    let covered = match id {
                        Some(id) => !split::cold_top(plan, runner, id),
                        None => outlet.covers(plan, site, key, census.pattern_cover),
                    };
                    let list = (split_root.as_deref() == key)
                        .then(|| split::width(plan, site.0 as usize))
                        .flatten();
                    let pane = *split && (implied.is_some() || split::pane(plan, site.0 as usize));
                    let attrs = form_attrs.as_mut().unwrap_or(&mut attrs);
                    let shown = pane
                        && split::append_cold_split_attrs(
                            plan,
                            runner,
                            id.or(key),
                            census.embed.is_some(),
                            covered,
                            list,
                            attrs,
                        );
                    split::append_cold_modal_attrs(plan, runner, site.0 as usize, &node, id, attrs);
                    if covered {
                        page.covered = true;
                        collect_links = false;
                        if !shown || split::cold_modal(plan, &node, runner) {
                            attrs.push_if(!*split, " data-route-pane");
                            if node.props.bool(PropId::Inert) != Some(true) {
                                interactive = false;
                                attrs.push_str(" inert");
                            }
                        }
                    } else if !*split && crate::output::marks_page(plan, &plan.node(site)) {
                        attrs.push_str(" data-route-pane=\"0\"");
                    }
                }
                PropId::NavigationKey => {}
                PropId::NavigationSplit
                    if *split
                        && split::width(plan, site.0 as usize).is_some()
                        && !split::stack_root(&node, runner) =>
                {
                    return Err(at(unsupported(
                        "navigationSplit belongs on the stack's root visit pane",
                    ))
                    .into());
                }
                PropId::NavigationSplit
                    if *split && split::is_placeholder(plan, site.0 as usize) =>
                {
                    attrs.push_str(" data-route-split-empty=\"\"");
                }
                id if *split && split::owns_property(plan, site.0 as usize, id) => {}
                id if split::browser_default(id, || value.as_str()) => {}
                PropId::Fe => {}
                PropId::SemanticTag => {
                    if value.as_str() == Some("remote-surface") {
                        attrs.push_str(" data-exact-surface=\"remote\"");
                    } else if value.as_str() == Some("widget-surface") {
                        attrs.push_str(" data-exact-surface=\"widget\"");
                    }
                }
                PropId::NavigationBack if value.as_str() == Some("") => {}
                PropId::Href if namespace == nodes::HTML => {
                    if tag != "a" {
                        return Err(
                            at(unsupported("A link handler needs anchor projection")).into()
                        );
                    }
                    let raw = value.as_str().unwrap_or("");
                    let unreachable =
                        |why| at(unsupported(format!("Unreachable link {raw}: {why}")));
                    props::href_url(raw).map_err(unreachable)?;
                    let href = crate::routes::href(plan, raw).map_err(unreachable)?;
                    let target = href.split('#').next().unwrap();
                    let sibling = crate::routes::external(plan, raw);
                    if !sibling
                        && href.starts_with('/')
                        && !href.starts_with("//")
                        && (!runner.route_matches(target)
                            || (!*live
                                && !census.native
                                && !routes.iter().any(|(url, _)| url == target)))
                    {
                        return Err(at(unsupported(format!("Unreachable link {href}"))).into());
                    }
                    if census.defer_route_links && census.deferred_route_hrefs.contains(&site) {
                        page.deferred_href = true;
                    } else {
                        attrs.push_str(&format!(" href=\"{}\"", escape(&href)));
                    }
                    // Formatting a local link can make it look like a sibling.
                    attrs.push_if(
                        !sibling && crate::routes::external(plan, &href),
                        " data-exact-local=\"1\"",
                    );
                    if collect_links && !sibling {
                        region_link = Some(href);
                    }
                }
                PropId::Target if tag == "a" && namespace == nodes::HTML => {
                    let raw = value.as_str().unwrap_or("");
                    let win_mode = props::exact_link_window(raw);
                    let needs_noopener = win_mode.is_some() || raw.eq_ignore_ascii_case("_blank");
                    if let Some(mode) = win_mode {
                        attrs.push_str(&format!(" target=\"_blank\" data-route-window=\"{mode}\""));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                    attrs.push_if(
                        needs_noopener && node.props.str(PropId::Rel).is_none(),
                        " rel=\"noopener\"",
                    );
                }
                PropId::Rel if tag == "a" && namespace == nodes::HTML => {
                    let needs_noopener = node.props.str(PropId::Target).is_some_and(|t| {
                        t.eq_ignore_ascii_case("_blank") || props::exact_link_window(t).is_some()
                    });
                    if needs_noopener {
                        let merged = props::merge_noopener(value.as_str());
                        attrs.push_str(&format!(" rel=\"{}\"", escape(&merged)));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                }
                PropId::Type if pressable => {}
                PropId::Type
                    if node.node_type == NodeType::Control
                        && matches!(tag, "progress" | "select") => {}
                PropId::Type if node.node_type == NodeType::Control && tag == "button" => {
                    attrs.push_str(" type=\"button\"")
                }
                PropId::AccessibilityRole | PropId::AccessibilityHeadingLevel
                    if heading.is_some() => {}
                PropId::FontShorthand if heading.is_some() => {}
                _ => {
                    let attr = attribute()?;
                    if id == PropId::Inert && !attr.is_empty() {
                        collect_links = false;
                    }
                    if tag == "img" && id == PropId::ImageSource {
                        img_src_at = Some(attrs.len());
                    }
                    if matches!(id, PropId::ImageSource | PropId::Poster) {
                        if let Some(path) =
                            crate::assets::image_paths::request(plan, value.as_str())
                        {
                            census.image_requests.insert((path, site.0 as usize));
                        }
                    }
                    if id == PropId::TestId && label.is_some_and(|l| l.fixed) {
                        row_id = attr;
                    } else if tag == "img" && id == PropId::Loading {
                        if let Some(pos) = img_src_at {
                            attrs.insert_str(pos, &attr);
                            img_src_at = Some(pos + attr.len());
                        } else {
                            attrs.push_str(&attr);
                        }
                    } else {
                        attrs.push_str(&attr);
                    }
                }
            }
            Ok(())
        })();
        if let Err(d) = result {
            let owner = property_owner(runner, site, id);
            let prefix = format!("Node {} needs ", site.0);
            census.refuse(owner, d.message.strip_prefix(&prefix).unwrap_or(&d.message));
        }
        // Document identity and native anchor roles are supplied by the HTML element.
        for binding in authored.bindings.iter() {
            let b = plan.binding(binding);
            if b.kind == exact_plan::BindingKind::Prop
                && b.id == id as u16
                && !*live
                && !crate::active::reads_state(plan, b.expr)
            {
                census.record(format!("binding {}", binding.0), "markup");
            }
        }
        census.record(key, "markup");
    }
    let literal_press = census
        .literal_window
        .filter(|_| authored.handlers.len == 1)
        .map(|tuple| crate::window_mode::bare_script(plan, tuple, &page.root_mode));
    if literal_press.is_some() {
        census.record("handler 0".into(), "script");
    } else if !*live
        && !census.native
        && page.active.node(
            plan,
            site,
            tag,
            Some(node.props),
            crate::active::form(plan),
            census,
        )
    {
        attrs.push_str(&format!(" data-{}=\"{}\"", props::ACTIVE_SITE_WORD, site.0));
    }
    attrs.push_if(page.selected_options.remove(&node.id), " selected");
    attrs.push_if(
        window.is_some() && node.props.str(PropId::AccessibilityRole).is_none(),
        " role=\"list\"",
    );
    use crate::list_window::Widget;
    let mut default_aria = |id: PropId, value: usize| {
        if !props::has_prop(plan, site.0 as usize, id) {
            attrs.push_str(&format!(r#" {}="{value}""#, id.widget_aria().unwrap().name));
        }
    };
    if window.is_some_and(|w| w.widget == Some(Widget::Grid)) {
        if let Some(collection) = runner.collection(node.id) {
            default_aria(PropId::AccessibilityRowCount, collection.count);
        }
    }
    match position {
        Some((Widget::Set, position, total)) => {
            default_aria(PropId::AccessibilityPosInSet, position);
            default_aria(PropId::AccessibilitySetSize, total);
        }
        Some((Widget::Grid, position, _)) => default_aria(PropId::AccessibilityRowIndex, position),
        None => (),
    }
    let in_dialog = tag == "dialog";
    let hero_visible = interactive && !in_dialog;
    if let Some(role) = part.wrapper {
        let hidden =
            crate::control_emission::pick(grouped::excluded(node), r#" aria-hidden="true""#);
        page.html.push_str(&format!(
            r#"<div role="{role}" {}{hidden}{}>"#,
            grouped::WRAP,
            live_key('g')
        ));
    }
    let login = submit::cold(plan, site, census, occurrences, &mut attrs);
    page.cold.login |= !*live && login.is_some() && census.embed.is_none();
    if form {
        if enabled && !crate::control::admission::outside(plan) {
            crate::control::admission::writer();
            page.cold.submit = true;
            attrs.push_str(" data-submit");
        }
        submit::open(&mut page.html, form_attrs, login.as_deref(), live_key('f'));
    }
    if census.development {
        page.elements
            .insert(path.clone(), range.expect("development ranges"));
    }
    page.html.push_str(&format!("<{tag}{attrs}"));
    if let Some((static_css, dyn_css)) = prefix_split {
        if dyn_css.is_empty() {
            page.html.push_str(&census.css_sheet.html_attr(&static_css));
        } else {
            page.html
                .push_str(&census.css_sheet.html_prefix_attr(&static_css));
            page.html
                .push_str(&styles::html_css(&dyn_css, styles::HtmlCss::Attribute));
            page.html.push('"');
        }
    } else if !css.is_empty() || !custom.is_empty() {
        if share && hoist == Hoist::Site {
            page.html.push_str(&census.css_sheet.html_attr(&css));
        } else {
            let css = styles::html_css(&css, styles::HtmlCss::Attribute);
            page.html
                .push_str(&format!(" style=\"{css}{}\"", escape(&custom)));
        }
    }
    // Group the attributes shared across rows before the item identifier.
    page.html.push_str(&row_id);
    page.html.push('>');
    if let Some(href) = region_link.filter(|_| collect_links) {
        record_region_link(&mut page.region_links, &href);
    }
    if hero_visible {
        props::record_hero_preload(plan, site.0 as usize, tag, &node, &mut page.hero_preloads);
    }
    if world {
        page.html.push_str(&crate::world::cold_canvas_html(
            plan,
            &authored,
            site.0 as usize,
            *live,
        ));
    }
    if tag == "select" {
        let chosen = runner.select_chosen(node.id).map(|choice| choice.view);
        page.selected_options.extend(chosen);
        page.html.push_str(&format!(
            "<option data-k=\"b{}{suffix}\" data-control-blank role=\"none\" hidden disabled{}></option>",
            site.0,
            if chosen.is_none() { " selected" } else { "" }
        ));
    }
    if let Some(art) = symbol {
        page.html.push_str(&art.content);
    }
    let void = nodes::is_void(tag);
    let mut close = crate::control_emission::optional(!void, || format!("</{tag}>"));
    close.push_if(login.is_some(), submit::BUTTON);
    close.push_if(form, "</form>");
    close.push_if(part.wrapper.is_some(), "</div>");
    if void || cold_mount && window.is_none() {
        page.html.push_str(&close);
        return Ok(None);
    }
    if !cold_mount {
        if tag == "textarea" {
            crate::control::textarea_markup(&mut page.html, node.props.str(PropId::Value));
        } else if let Some(markup) = row.or(constant.as_ref()) {
            census.layout_defaults.markdown.include(markup);
            let links = collect_links.then_some((*plan, &mut page.region_links));
            // Content::data gives baked children keys local to their row.
            let suffix = if row.is_some() { "" } else { &suffix };
            page.html
                .push_str(&markup.html(live.then_some((site.0 as usize, suffix)), links));
        } else if matches!(
            node.node_type,
            NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
        ) {
            page.html
                .push_str(&escape(node.props.str(PropId::Text).unwrap_or("")));
        }
    }
    Ok(Some(OpenElement {
        close,
        collect_links,
        interactive,
        label: label.is_some(),
        saved_preloads: in_dialog.then(|| page.hero_preloads.len()),
        literal_press,
        enabled,
        window,
    }))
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
